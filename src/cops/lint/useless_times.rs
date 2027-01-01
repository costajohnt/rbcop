use crate::prelude::*;
use ruby_prism::Visit;

pub const NAME: &str = "Lint/UselessTimes";
pub static COP: UselessTimes = UselessTimes;
pub struct UselessTimes;

/// `orphans_loop_control_keyword?`: a next/break/redo in the body not nested in an inner
/// block/lambda/loop.
#[derive(Default)]
struct Orphans {
    depth: usize,
    found: bool,
}

impl<'pr> Visit<'pr> for Orphans {
    fn visit_branch_node_enter(&mut self, node: Node<'pr>) {
        use kind::*;
        if matches!(kind::of(&node), NEXT_NODE | BREAK_NODE) && self.depth == 0 {
            self.found = true;
        }
    }
    fn visit_leaf_node_enter(&mut self, node: Node<'pr>) {
        if matches!(kind::of(&node), kind::NEXT_NODE | kind::BREAK_NODE | kind::REDO_NODE) && self.depth == 0 {
            self.found = true;
        }
    }
    fn visit_block_node(&mut self, node: &ruby_prism::BlockNode<'pr>) {
        self.depth += 1;
        ruby_prism::visit_block_node(self, node);
        self.depth -= 1;
    }
    fn visit_lambda_node(&mut self, node: &ruby_prism::LambdaNode<'pr>) {
        self.depth += 1;
        ruby_prism::visit_lambda_node(self, node);
        self.depth -= 1;
    }
    fn visit_while_node(&mut self, node: &ruby_prism::WhileNode<'pr>) {
        self.depth += 1;
        ruby_prism::visit_while_node(self, node);
        self.depth -= 1;
    }
    fn visit_until_node(&mut self, node: &ruby_prism::UntilNode<'pr>) {
        self.depth += 1;
        ruby_prism::visit_until_node(self, node);
        self.depth -= 1;
    }
    fn visit_for_node(&mut self, node: &ruby_prism::ForNode<'pr>) {
        self.depth += 1;
        ruby_prism::visit_for_node(self, node);
        self.depth -= 1;
    }
}

/// `writes_argument?` and `argument_references` over the block's body.
struct ArgumentUse<'a> {
    name: &'a [u8],
    /// Assigned, or declared again as a parameter.
    found: bool,
    /// Reads of the argument.
    reads: Vec<(usize, usize)>,
    /// A read is not `replaceable_reference?`: a pin (`^i`), in `defined?`, or `{ i: }`.
    fixed: bool,
}

impl<'pr> ArgumentUse<'_> {
    fn declares(&mut self, name: Option<ruby_prism::ConstantId<'pr>>) {
        self.found |= name.is_some_and(|n| n.as_slice() == self.name);
    }

    /// The reads that `visit` finds can't be replaced.
    fn keep(&mut self, visit: impl FnOnce(&mut Self)) {
        let before = self.reads.len();
        visit(self);
        self.fixed |= self.reads.len() > before;
    }
}

impl<'pr> Visit<'pr> for ArgumentUse<'_> {
    fn visit_local_variable_read_node(&mut self, node: &ruby_prism::LocalVariableReadNode<'pr>) {
        if node.name().as_slice() == self.name {
            self.reads.push(helpers::node_types::range(&node.as_node()));
        }
    }
    fn visit_pinned_variable_node(&mut self, node: &ruby_prism::PinnedVariableNode<'pr>) {
        self.keep(|v| ruby_prism::visit_pinned_variable_node(v, node));
    }
    fn visit_implicit_node(&mut self, node: &ruby_prism::ImplicitNode<'pr>) {
        self.keep(|v| ruby_prism::visit_implicit_node(v, node));
    }
    fn visit_defined_node(&mut self, node: &ruby_prism::DefinedNode<'pr>) {
        self.keep(|v| ruby_prism::visit_defined_node(v, node));
    }
    fn visit_required_parameter_node(&mut self, node: &ruby_prism::RequiredParameterNode<'pr>) {
        self.declares(Some(node.name()));
    }
    fn visit_optional_parameter_node(&mut self, node: &ruby_prism::OptionalParameterNode<'pr>) {
        self.declares(Some(node.name()));
        ruby_prism::visit_optional_parameter_node(self, node);
    }
    fn visit_rest_parameter_node(&mut self, node: &ruby_prism::RestParameterNode<'pr>) {
        self.declares(node.name());
    }
    fn visit_required_keyword_parameter_node(&mut self, node: &ruby_prism::RequiredKeywordParameterNode<'pr>) {
        self.declares(Some(node.name()));
    }
    fn visit_optional_keyword_parameter_node(&mut self, node: &ruby_prism::OptionalKeywordParameterNode<'pr>) {
        self.declares(Some(node.name()));
        ruby_prism::visit_optional_keyword_parameter_node(self, node);
    }
    fn visit_keyword_rest_parameter_node(&mut self, node: &ruby_prism::KeywordRestParameterNode<'pr>) {
        self.declares(node.name());
    }
    fn visit_block_parameter_node(&mut self, node: &ruby_prism::BlockParameterNode<'pr>) {
        self.declares(node.name());
    }
    fn visit_block_local_variable_node(&mut self, node: &ruby_prism::BlockLocalVariableNode<'pr>) {
        self.declares(Some(node.name()));
    }
    fn visit_local_variable_write_node(&mut self, node: &ruby_prism::LocalVariableWriteNode<'pr>) {
        self.found |= node.name().as_slice() == self.name;
        ruby_prism::visit_local_variable_write_node(self, node);
    }
    fn visit_local_variable_target_node(&mut self, node: &ruby_prism::LocalVariableTargetNode<'pr>) {
        self.found |= node.name().as_slice() == self.name;
    }
    fn visit_local_variable_operator_write_node(&mut self, node: &ruby_prism::LocalVariableOperatorWriteNode<'pr>) {
        self.found |= node.name().as_slice() == self.name;
        ruby_prism::visit_local_variable_operator_write_node(self, node);
    }
    fn visit_local_variable_or_write_node(&mut self, node: &ruby_prism::LocalVariableOrWriteNode<'pr>) {
        self.found |= node.name().as_slice() == self.name;
        ruby_prism::visit_local_variable_or_write_node(self, node);
    }
    fn visit_local_variable_and_write_node(&mut self, node: &ruby_prism::LocalVariableAndWriteNode<'pr>) {
        self.found |= node.name().as_slice() == self.name;
        ruby_prism::visit_local_variable_and_write_node(self, node);
    }
}

enum Fix {
    None,
    Remove(usize, usize),
    Replace(usize, usize, String),
}

impl Cop for UselessTimes {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE]
    }

    fn restrict_on_send(&self) -> &'static [&'static str] {
        &["times"]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let call = node.as_call_node().unwrap();
        if is_csend(&call) || method_name(&call) != "times" || call.arguments().is_some() {
            return;
        }
        let Some(int) = call.receiver().and_then(|r| r.as_integer_node()) else { return };
        let count: i64 = match node_text(&int.as_node()).replace('_', "").parse() {
            Ok(v) => v,
            Err(_) => return,
        };
        let mut proc_name: Option<String> = None;
        let mut block = None;
        match call.block() {
            None => {}
            Some(b) => match (b.as_block_argument_node(), b.as_block_node()) {
                (Some(ba), _) => match ba.expression().and_then(|e| e.as_symbol_node()) {
                    Some(s) => proc_name = Some(String::from_utf8_lossy(s.unescaped()).into_owned()),
                    None => return,
                },
                (_, Some(bn)) => block = Some(bn),
                _ => return,
            },
        }
        if count > 1 {
            return;
        }
        let (start, end) = if block.is_some() {
            let l = node.location();
            (l.start_offset(), l.end_offset())
        } else {
            send_range(&call)
        };
        let src = cx.src;
        let line_start = src.line_start(src.line_of(start));
        let own_line = src.text[line_start..start].chars().all(|c| matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0c' | '\x0b'));
        let n = cx.ancestors.len();
        let parent_send = match cx.ancestors.last().map(kind::of) {
            Some(kind::CALL_NODE) => cx.ancestors[n - 1].as_call_node().is_some_and(|c| {
                !is_csend(&c) && c.receiver().is_some_and(|r| r.location().start_offset() == start)
            }),
            Some(kind::ARGUMENTS_NODE) => {
                n >= 2 && cx.ancestors[n - 2].as_call_node().is_some_and(|c| !is_csend(&c))
            }
            _ => false,
        };
        let fix = if !own_line || parent_send {
            Fix::None
        } else {
            let block_type = block.as_ref().is_some_and(|b| b.parameters().is_none_or(|p| p.as_block_parameters_node().is_some()));
            let body_nil = block.as_ref().is_some_and(|b| b.body().is_none());
            if count < 1 || (block_type && body_nil) {
                // code_after?
                let rest = src.text[end..].split('\n').next().unwrap_or("").trim_start_matches(helpers::ruby_string::is_space);
                if rest.is_empty() || rest.starts_with('#') {
                    let (s, e) = helpers::whole_lines::range_by_whole_lines(src.text, start, end, true);
                    Fix::Remove(s, e)
                } else {
                    Fix::None
                }
            } else if let Some(p) = &proc_name {
                Fix::Replace(start, end, p.clone())
            } else if block_type {
                self.block_fix(cx, block.as_ref().unwrap(), start, end).unwrap_or(Fix::None)
            } else {
                Fix::None
            }
        };
        cx.add_fix(start, end, format!("Useless call to `{count}.times` detected."), |c| match fix {
            Fix::None => {}
            Fix::Remove(s, e) => c.remove(s, e),
            Fix::Replace(s, e, t) => c.replace(s, e, &t),
        });
    }
}

impl UselessTimes {
    fn block_fix(&self, cx: &Cx, b: &ruby_prism::BlockNode, start: usize, end: usize) -> Option<Fix> {
        let params: Vec<Node> = b
            .parameters()
            .and_then(|p| p.as_block_parameters_node())
            .map(|bp| {
                let mut v: Vec<Node> = Vec::new();
                if let Some(p) = bp.parameters() {
                    v.extend(p.requireds().iter());
                    v.extend(p.optionals().iter());
                    v.extend(p.rest().filter(|r| r.as_implicit_rest_node().is_none()));
                    v.extend(p.posts().iter());
                    v.extend(p.keywords().iter());
                    v.extend(p.keyword_rest());
                    v.extend(p.block().map(|x| x.as_node()));
                }
                v.extend(bp.locals().iter());
                v
            })
            .unwrap_or_default();
        let block_arg = (params.len() == 1).then(|| params[0].as_required_parameter_node()).flatten().map(|r| r.name());
        if params.len() > 1 {
            return None;
        }
        let body = b.body()?;
        let mut orphans = Orphans::default();
        orphans.visit(&body);
        if orphans.found || (params.len() == 1 && block_arg.is_none()) {
            return None;
        }
        // needs_enclosing_block?
        let single = body.as_statements_node().filter(|s| s.body().len() == 1).and_then(|s| s.body().first());
        let rescue = body.as_begin_node().is_some_and(|b| b.begin_keyword_loc().is_none())
            || single.is_some_and(|n| n.as_rescue_modifier_node().is_some());
        if rescue || helpers::heredoc::last_heredoc_end(&body).is_some() {
            return None;
        }
        let (bs, be) = body_range(&body);
        let mut source = cx.src.text[bs..be].to_string();
        if let Some(name) = &block_arg {
            let mut uses = ArgumentUse { name: name.as_slice(), found: false, reads: Vec::new(), fixed: false };
            uses.visit(&body);
            let in_defined = cx.ancestors.iter().any(|a| a.as_defined_node().is_some());
            if uses.found || uses.fixed || (in_defined && !uses.reads.is_empty()) {
                return None;
            }
            uses.reads.sort_unstable();
            for &(s, e) in uses.reads.iter().rev() {
                source.replace_range(s - bs..e - bs, "0");
            }
        }
        // fix_indentation
        let (from, to) = (cx.src.column(start), cx.src.column(bs));
        let begins_its_line = cx.src.begins_its_line(bs);
        let mut out: Vec<String> = Vec::new();
        for (i, line) in source.split('\n').enumerate() {
            let blanks = line.len() - line.trim_start_matches([' ', '\t']).len();
            let excess = match blanks.checked_sub(from) {
                Some(n) if i > 0 && to > from && (begins_its_line || n >= to - from) => n.min(to - from),
                _ => 0,
            };
            out.push(if excess > 0 { format!("{}{}", &line[..from], &line[from + excess..]) } else { line.to_string() });
        }
        // String#split drops trailing empty strings.
        while out.len() > 1 && out.last().is_some_and(|l| l.is_empty()) {
            out.pop();
        }
        Some(Fix::Replace(start, end, out.join("\n")))
    }
}
