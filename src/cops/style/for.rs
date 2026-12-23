use crate::helpers::block_args;
use crate::helpers::node_types::range;
use crate::prelude::*;
use ruby_prism::Visit;

pub const NAME: &str = "Style/For";
pub static COP: For = For;
pub struct For;

const IMPLICIT_PARAMETERS: &[&str] = &["_1", "_2", "_3", "_4", "_5", "_6", "_7", "_8", "_9", "it"];

/// ForToEachCorrector#requires_parentheses?
fn requires_parentheses(node: &Node) -> bool {
    match node {
        Node::CallNode { .. } => {
            let c = node.as_call_node().unwrap();
            !is_csend(&c)
                && c.block().is_none_or(|b| b.as_block_node().is_none())
                && helpers::node_types::is_operator_method(method_name(&c))
        }
        Node::RangeNode { .. } | Node::AndNode { .. } | Node::OrNode { .. } => true,
        _ => false,
    }
}

/// `node.variable.each_node.all? { |n| n.type?(:lvasgn, :mlhs, :splat) }`
fn local_targets(node: &Node) -> bool {
    match node {
        Node::LocalVariableTargetNode { .. } | Node::ImplicitRestNode { .. } => true,
        Node::SplatNode { .. } => node.as_splat_node().unwrap().expression().is_none_or(|e| local_targets(&e)),
        Node::MultiTargetNode { .. } => {
            let m = node.as_multi_target_node().unwrap();
            m.lefts().iter().chain(m.rest()).chain(m.rights().iter()).all(|n| local_targets(&n))
        }
        _ => false,
    }
}

/// A reference to `_1`..`_9` or `it` outside any block below the `for` (`implicit_parameter?`).
#[derive(Default)]
struct ImplicitRef {
    blocks: usize,
    found: bool,
}

impl<'pr> Visit<'pr> for ImplicitRef {
    fn visit_branch_node_enter(&mut self, node: Node<'pr>) {
        self.check(&node);
    }
    fn visit_leaf_node_enter(&mut self, node: Node<'pr>) {
        self.check(&node);
    }
    fn visit_block_node(&mut self, node: &ruby_prism::BlockNode<'pr>) {
        self.blocks += 1;
        ruby_prism::visit_block_node(self, node);
        self.blocks -= 1;
    }
    fn visit_lambda_node(&mut self, node: &ruby_prism::LambdaNode<'pr>) {
        self.blocks += 1;
        ruby_prism::visit_lambda_node(self, node);
        self.blocks -= 1;
    }
}

impl ImplicitRef {
    fn check(&mut self, node: &Node) {
        if self.blocks > 0 {
            return;
        }
        let name = match node {
            Node::LocalVariableReadNode { .. } => Some(node.as_local_variable_read_node().unwrap().name().as_slice()),
            Node::ItLocalVariableReadNode { .. } => Some(&b"it"[..]),
            Node::CallNode { .. } => {
                let c = node.as_call_node().unwrap();
                // A call owning a block literal sits inside that block in parser terms.
                (c.receiver().is_none() && c.arguments().is_none() && c.block().is_none()).then(|| c.name().as_slice())
            }
            _ => None,
        };
        self.found |= name.is_some_and(|n| IMPLICIT_PARAMETERS.iter().any(|p| p.as_bytes() == n));
    }
}

/// `convertible_to_for?` argument check: no lone restarg, only arg / restarg / mlhs inside.
fn plain_args(nodes: &[Node]) -> bool {
    nodes.iter().all(|n| match n {
        Node::RequiredParameterNode { .. } | Node::RestParameterNode { .. } | Node::SplatNode { .. } => true,
        Node::MultiTargetNode { .. } => plain_args(&block_args::mlhs_children(n)),
        _ => false,
    })
}

/// ForToEachCorrector#block_parameters: the loop variables without the trailing commas that a block
/// parameter list can't have (`(a, b,)`), and with the one it needs (`a,`).
fn block_parameters(src: &crate::source::Source, index: &Node) -> String {
    #[derive(Default)]
    struct Gaps(Vec<(usize, usize)>);
    impl<'pr> Visit<'pr> for Gaps {
        fn visit_multi_target_node(&mut self, node: &ruby_prism::MultiTargetNode<'pr>) {
            if let Some(close) = node.rparen_loc()
                && let Some(last) = block_args::mlhs_children(&node.as_node()).last()
            {
                self.0.push((last.location().end_offset(), close.start_offset()));
            }
            ruby_prism::visit_multi_target_node(self, node);
        }
    }
    let (start, mut end) = range(index);
    let mut trailing_comma = false;
    if let Some(m) = index.as_multi_target_node().filter(|m| m.lparen_loc().is_none()) {
        let children = block_args::mlhs_children(&m.as_node());
        // parser's range stops at the last variable, before a trailing comma.
        end = children.last().map_or(end, |n| n.location().end_offset());
        trailing_comma = children.len() == 1;
    }
    let mut gaps = Gaps::default();
    gaps.visit(index);
    gaps.0.sort_unstable();
    let mut source = src.slice(start, end).to_string();
    for (s, e) in gaps.0.into_iter().rev().filter(|&(s, e)| src.slice(s, e).contains(',')) {
        source.replace_range(s - start..e - start, "");
    }
    if trailing_comma {
        source.push(',');
    }
    source
}

/// `leaked_variable_names`: the block's parameters, and the variables assigned in its body outside
/// nested blocks and definitions.
struct LeakedNames<'pr>(Vec<&'pr [u8]>);

impl<'pr> LeakedNames<'pr> {
    fn assigned(&mut self, name: ruby_prism::ConstantId<'pr>) {
        self.0.push(name.as_slice());
    }
}

impl<'pr> Visit<'pr> for LeakedNames<'pr> {
    fn visit_required_parameter_node(&mut self, n: &ruby_prism::RequiredParameterNode<'pr>) {
        self.0.push(n.name().as_slice());
    }
    fn visit_rest_parameter_node(&mut self, n: &ruby_prism::RestParameterNode<'pr>) {
        self.0.extend(n.name().map(|n| n.as_slice()));
    }
    fn visit_local_variable_write_node(&mut self, n: &ruby_prism::LocalVariableWriteNode<'pr>) {
        self.assigned(n.name());
        ruby_prism::visit_local_variable_write_node(self, n);
    }
    fn visit_local_variable_target_node(&mut self, n: &ruby_prism::LocalVariableTargetNode<'pr>) {
        self.assigned(n.name());
    }
    fn visit_local_variable_operator_write_node(&mut self, n: &ruby_prism::LocalVariableOperatorWriteNode<'pr>) {
        self.assigned(n.name());
        ruby_prism::visit_local_variable_operator_write_node(self, n);
    }
    fn visit_local_variable_or_write_node(&mut self, n: &ruby_prism::LocalVariableOrWriteNode<'pr>) {
        self.assigned(n.name());
        ruby_prism::visit_local_variable_or_write_node(self, n);
    }
    fn visit_local_variable_and_write_node(&mut self, n: &ruby_prism::LocalVariableAndWriteNode<'pr>) {
        self.assigned(n.name());
        ruby_prism::visit_local_variable_and_write_node(self, n);
    }
    // Pattern and regexp capture targets are no parser `lvasgn`.
    fn visit_in_node(&mut self, n: &ruby_prism::InNode<'pr>) {
        if let Some(s) = n.statements() {
            self.visit_statements_node(&s);
        }
    }
    fn visit_match_required_node(&mut self, n: &ruby_prism::MatchRequiredNode<'pr>) {
        self.visit(&n.value());
    }
    fn visit_match_predicate_node(&mut self, n: &ruby_prism::MatchPredicateNode<'pr>) {
        self.visit(&n.value());
    }
    fn visit_match_write_node(&mut self, n: &ruby_prism::MatchWriteNode<'pr>) {
        self.visit_call_node(&n.call());
    }
    // A parser `block` holds its call's receiver and arguments too.
    fn visit_call_node(&mut self, n: &ruby_prism::CallNode<'pr>) {
        if n.block().is_none_or(|b| b.as_block_node().is_none()) {
            ruby_prism::visit_call_node(self, n);
        }
    }
    fn visit_super_node(&mut self, n: &ruby_prism::SuperNode<'pr>) {
        if n.block().is_none_or(|b| b.as_block_node().is_none()) {
            ruby_prism::visit_super_node(self, n);
        }
    }
    fn visit_forwarding_super_node(&mut self, _: &ruby_prism::ForwardingSuperNode<'pr>) {}
    fn visit_lambda_node(&mut self, _: &ruby_prism::LambdaNode<'pr>) {}
    fn visit_def_node(&mut self, _: &ruby_prism::DefNode<'pr>) {}
    fn visit_class_node(&mut self, _: &ruby_prism::ClassNode<'pr>) {}
    fn visit_module_node(&mut self, _: &ruby_prism::ModuleNode<'pr>) {}
    fn visit_singleton_class_node(&mut self, _: &ruby_prism::SingletonClassNode<'pr>) {}
}

/// `leaked_variable_called_later?`: after `after`, in the same definition, a call that the loop's
/// variables would turn into a variable read.
struct CalledLater<'a> {
    names: Vec<&'a [u8]>,
    after: usize,
    found: bool,
}

impl CalledLater<'_> {
    /// A definition after the block has its own variables.
    fn other_scope(&self, node: &Node) -> bool {
        node.location().start_offset() >= self.after
    }
}

impl<'pr> Visit<'pr> for CalledLater<'_> {
    fn visit_call_node(&mut self, n: &ruby_prism::CallNode<'pr>) {
        self.found |= n.location().start_offset() >= self.after
            && n.receiver().is_none()
            && n.closing_loc().is_none_or(|l| l.as_slice() != b")")
            && self.names.contains(&n.name().as_slice());
        ruby_prism::visit_call_node(self, n);
    }
    fn visit_def_node(&mut self, n: &ruby_prism::DefNode<'pr>) {
        if !self.other_scope(&n.as_node()) {
            ruby_prism::visit_def_node(self, n);
        }
    }
    fn visit_class_node(&mut self, n: &ruby_prism::ClassNode<'pr>) {
        if !self.other_scope(&n.as_node()) {
            ruby_prism::visit_class_node(self, n);
        }
    }
    fn visit_module_node(&mut self, n: &ruby_prism::ModuleNode<'pr>) {
        if !self.other_scope(&n.as_node()) {
            ruby_prism::visit_module_node(self, n);
        }
    }
    fn visit_singleton_class_node(&mut self, n: &ruby_prism::SingletonClassNode<'pr>) {
        if !self.other_scope(&n.as_node()) {
            ruby_prism::visit_singleton_class_node(self, n);
        }
    }
}

fn leaked_variable_called_later(cx: &Cx, vars: &[Node], body: Option<Node>, after: usize) -> bool {
    let mut names = LeakedNames(Vec::new());
    vars.iter().chain(&body).for_each(|n| names.visit(n));
    // innermost_scope: the closest block or definition, else the whole file.
    let scope = cx.ancestors.iter().rev().find(|a| {
        helpers::node_types::literal_block(a).is_some()
            || matches!(
                kind::of(a),
                kind::BLOCK_NODE
                    | kind::LAMBDA_NODE
                    | kind::DEF_NODE
                    | kind::CLASS_NODE
                    | kind::MODULE_NODE
                    | kind::SINGLETON_CLASS_NODE
            )
    });
    let Some(scope) = scope.or(cx.src.root.as_ref()) else { return false };
    let mut v = CalledLater { names: names.0, after, found: false };
    v.visit(scope);
    v.found
}

/// EachToForCorrector#loop_variable
fn loop_variable(node: &Node) -> String {
    if node.as_multi_target_node().is_none() {
        return node_text(node).to_string();
    }
    let children = block_args::mlhs_children(node);
    let vars: Vec<String> = children.iter().map(loop_variable).collect();
    let lone = children.len() == 1 && !matches!(children[0], Node::SplatNode { .. } | Node::RestParameterNode { .. });
    if lone { format!("({},)", vars.join(", ")) } else { format!("({})", vars.join(", ")) }
}

impl Cop for For {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::FOR_NODE, kind::CALL_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let each_style = cx.cfg.str("EnforcedStyle") != Some("for");
        let src = cx.src;
        if let Some(f) = node.as_for_node() {
            if !each_style {
                return cx.correct_style_detected();
            }
            let coll = f.collection();
            let (open, close) = if requires_parentheses(&coll) { ("(", ")") } else { ("", "") };
            let dot = if coll.as_call_node().is_some_and(|c| is_csend(&c)) { "&." } else { "." };
            let correction = format!("{close}{dot}each do |{}|", block_parameters(src, &f.index()));
            let loc = node.location();
            let (s, e) = (loc.start_offset(), loc.end_offset());
            let (coll_start, coll_end) = range(&coll);
            let end = f.do_keyword_loc().map_or(coll_end, |d| d.end_offset());
            // convertible_to_each?: local loop variables only, and no `_1` / `it` in the body.
            let convertible = local_targets(&f.index())
                && f.statements().is_none_or(|b| {
                    let mut v = ImplicitRef::default();
                    v.visit(&b.as_node());
                    !v.found
                });
            if cx.block_runs(s, e) {
                cx.opposite_style_detected();
            }
            cx.add_fix(s, e, "Prefer `each` over `for`.", |c| {
                if convertible {
                    c.replace(s, coll_start, open);
                    c.replace(coll_end, end, &correction);
                }
            });
            return;
        }
        let call = node.as_call_node().unwrap();
        let Some(block) = call.block().and_then(|b| b.as_block_node()) else { return };
        let (open, close) = (block.opening_loc(), block.closing_loc());
        if src.line_of(open.start_offset()) == src.line_of(close.start_offset())
            || method_name(&call) != "each"
            || call.arguments().is_some()
        {
            return;
        }
        if each_style {
            return cx.correct_style_detected();
        }
        let Some(recv) = call.receiver() else { return };
        // convertible_to_for?: not a numbered / `it` block, plain arguments only.
        let params = match block.parameters() {
            None => None,
            Some(p) => match p.as_block_parameters_node() {
                Some(bp) => Some(bp),
                None => return,
            },
        };
        let vars: Vec<Node> = params.as_ref().map(block_args::children).unwrap_or_default();
        if (vars.len() == 1 && vars[0].as_rest_parameter_node().is_some()) || !plain_args(&vars) {
            return;
        }
        if block.body().is_some_and(|b| helpers::node_types::rescue_or_ensure_body(&b)) {
            return;
        }
        // do_end_block_in_collection?
        #[derive(Default)]
        struct DoEnd(bool);
        impl<'pr> Visit<'pr> for DoEnd {
            fn visit_block_node(&mut self, node: &ruby_prism::BlockNode<'pr>) {
                self.0 |= node.opening_loc().as_slice() == b"do";
                ruby_prism::visit_block_node(self, node);
            }
            fn visit_lambda_node(&mut self, node: &ruby_prism::LambdaNode<'pr>) {
                self.0 |= node.opening_loc().as_slice() == b"do";
                ruby_prism::visit_lambda_node(self, node);
            }
        }
        let mut d = DoEnd::default();
        d.visit(&recv);
        if d.0 {
            return;
        }
        let (s, e) = range(node);
        if leaked_variable_called_later(cx, &vars, block.body(), e) {
            return;
        }
        let (end, names) = if vars.is_empty() {
            (open.end_offset(), "_".to_string())
        } else {
            let p = params.as_ref().unwrap().location();
            let mut names = vars.iter().map(loop_variable).collect::<Vec<_>>().join(", ");
            // `|a, |` keeps its trailing comma.
            let args_src = &src.text[p.start_offset()..p.end_offset()];
            if args_src.strip_suffix('|').is_some_and(|a| a.trim_end_matches(|c: char| c.is_ascii_whitespace()).ends_with(',')) {
                names.push(',');
            }
            (p.end_offset(), names)
        };
        let recv_end = range(&recv).1;
        // padding_needed?: a space before code that directly follows.
        let padding = |pos: usize| src.text[pos..].chars().next().is_some_and(|c| !c.is_whitespace());
        let opening = if padding(end) { " do " } else { " do" };
        let braces = open.as_slice() == b"{";
        let (cs, ce) = (close.start_offset(), close.end_offset());
        let closing = if src.text[..cs].chars().next_back().is_some_and(|c| !c.is_whitespace()) { " end" } else { "end" };
        // offense_range: a chain starts at its `each` line.
        let selector = call.message_loc().map_or(s, |l| l.start_offset());
        let from = if src.line_of(selector) == src.line_of(s) {
            s
        } else {
            let line = src.line_start(src.line_of(selector));
            line + src.text[line..].bytes().take_while(|&c| helpers::parser_tokens::is_ruby_space(c)).count()
        };
        if cx.block_runs(from, e) {
            cx.opposite_style_detected();
        }
        cx.add_fix(from, e, "Prefer `for` over `each`.", |c| {
            c.insert_before(s, e, &format!("for {names} in "));
            c.replace(recv_end, end, opening);
            if braces {
                c.replace(cs, ce, closing);
            }
        });
    }
}
