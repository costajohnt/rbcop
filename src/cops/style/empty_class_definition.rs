use crate::prelude::*;
use ruby_prism::Visit;

pub const NAME: &str = "Style/EmptyClassDefinition";
pub static COP: EmptyClassDefinition = EmptyClassDefinition;
pub struct EmptyClassDefinition;

/// rubocop-ast `children.empty?` for a class body node.
fn childless(node: &Node) -> bool {
    match kind::of(node) {
        kind::NIL_NODE
        | kind::TRUE_NODE
        | kind::FALSE_NODE
        | kind::SELF_NODE
        | kind::FORWARDING_SUPER_NODE
        | kind::REDO_NODE
        | kind::RETRY_NODE => true,
        kind::RETURN_NODE => node.as_return_node().unwrap().arguments().is_none(),
        kind::BREAK_NODE => node.as_break_node().unwrap().arguments().is_none(),
        kind::NEXT_NODE => node.as_next_node().unwrap().arguments().is_none(),
        kind::YIELD_NODE => node.as_yield_node().unwrap().arguments().is_none(),
        kind::SUPER_NODE => {
            let s = node.as_super_node().unwrap();
            s.arguments().is_none() && s.block().is_none()
        }
        kind::ARRAY_NODE => node.as_array_node().unwrap().elements().iter().next().is_none(),
        kind::HASH_NODE => node.as_hash_node().unwrap().elements().iter().next().is_none(),
        kind::PARENTHESES_NODE => node.as_parentheses_node().unwrap().body().is_none(),
        kind::BEGIN_NODE => {
            let b = node.as_begin_node().unwrap();
            b.statements().is_none() && b.rescue_clause().is_none() && b.else_clause().is_none() && b.ensure_clause().is_none()
        }
        // An empty heredoc is a childless `dstr`.
        kind::STRING_NODE | kind::INTERPOLATED_STRING_NODE => {
            is_heredoc(node)
                && node.as_string_node().is_some_and(|s| s.content_loc().start_offset() == s.content_loc().end_offset())
        }
        _ => false,
    }
}

/// `do_end_block_with_command_call?`: a `do...end` block on a command call, outside any nested
/// statements.
struct DoEndOnCommand(bool);

impl DoEndOnCommand {
    fn check(&mut self, block: Option<Node>, args: bool, closing: Option<ruby_prism::Location>) -> bool {
        let Some(block) = block.and_then(|b| b.as_block_node()) else { return false };
        self.0 |=
            block.opening_loc().as_slice() == b"do" && args && closing.is_none_or(|l| l.as_slice() != b")");
        true
    }
}

impl<'pr> Visit<'pr> for DoEndOnCommand {
    fn visit_call_node(&mut self, node: &ruby_prism::CallNode<'pr>) {
        if !self.check(node.block(), node.arguments().is_some(), node.closing_loc()) {
            return ruby_prism::visit_call_node(self, node);
        }
        // Only the block's send is searched, not its body.
        if let Some(r) = node.receiver() {
            self.visit(&r);
        }
        if let Some(a) = node.arguments() {
            self.visit_arguments_node(&a);
        }
    }
    fn visit_super_node(&mut self, node: &ruby_prism::SuperNode<'pr>) {
        if !self.check(node.block(), node.arguments().is_some(), node.rparen_loc()) {
            return ruby_prism::visit_super_node(self, node);
        }
        if let Some(a) = node.arguments() {
            self.visit_arguments_node(&a);
        }
    }
    fn visit_block_node(&mut self, _: &ruby_prism::BlockNode<'pr>) {}
    fn visit_lambda_node(&mut self, _: &ruby_prism::LambdaNode<'pr>) {}
    // STATEMENTS_TYPES
    fn visit_parentheses_node(&mut self, _: &ruby_prism::ParenthesesNode<'pr>) {}
    fn visit_embedded_statements_node(&mut self, _: &ruby_prism::EmbeddedStatementsNode<'pr>) {}
    fn visit_begin_node(&mut self, _: &ruby_prism::BeginNode<'pr>) {}
    fn visit_if_node(&mut self, _: &ruby_prism::IfNode<'pr>) {}
    fn visit_unless_node(&mut self, _: &ruby_prism::UnlessNode<'pr>) {}
    fn visit_case_node(&mut self, _: &ruby_prism::CaseNode<'pr>) {}
    fn visit_case_match_node(&mut self, _: &ruby_prism::CaseMatchNode<'pr>) {}
    fn visit_while_node(&mut self, _: &ruby_prism::WhileNode<'pr>) {}
    fn visit_until_node(&mut self, _: &ruby_prism::UntilNode<'pr>) {}
    fn visit_for_node(&mut self, _: &ruby_prism::ForNode<'pr>) {}
    fn visit_def_node(&mut self, _: &ruby_prism::DefNode<'pr>) {}
    fn visit_class_node(&mut self, _: &ruby_prism::ClassNode<'pr>) {}
    fn visit_module_node(&mut self, _: &ruby_prism::ModuleNode<'pr>) {}
    fn visit_singleton_class_node(&mut self, _: &ruby_prism::SingletonClassNode<'pr>) {}
}

impl Cop for EmptyClassDefinition {
    fn correctable(&self) -> bool {
        true
    }
    fn kinds(&self) -> &'static [usize] {
        &[kind::CLASS_NODE, kind::CONSTANT_WRITE_NODE, kind::CONSTANT_PATH_WRITE_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let style = cx.cfg.str("EnforcedStyle").unwrap_or("");
        // `cop_config.fetch('AllowedParentClasses', []).include?`: a substring test on a String.
        let allowed = |name: &str| cx.cfg.includes("AllowedParentClasses", name);
        if let Some(class) = node.as_class_node() {
            if style != "class_new" {
                return;
            }
            let Some(parent) = class.superclass() else { return };
            if class.body().is_some_and(|b| match b.as_statements_node() {
                Some(st) => {
                    let list: Vec<Node> = st.body().iter().collect();
                    !(list.len() == 1 && childless(&list[0]))
                }
                None => true,
            }) {
                return;
            }
            let parent_src = node_text(&parent);
            if allowed(parent_src) {
                return;
            }
            let mut v = DoEndOnCommand(false);
            v.visit(&parent);
            if v.0 {
                return;
            }
            let replacement = format!("{} = Class.new({parent_src})", node_text(&class.constant_path()));
            let loc = node.location();
            let (s, e) = (loc.start_offset(), loc.end_offset());
            let msg = "Use `Class.new` instead of the `class` keyword to define an empty class.";
            cx.add_fix(s, e, msg, |c| c.replace(s, e, &replacement));
            return;
        }
        if style != "class_keyword" && style != "class_definition" {
            return;
        }
        // `(casgn _ _ $(send (const {nil? cbase} :Class) :new _))`
        let (value, name) = if let Some(w) = node.as_constant_write_node() {
            (w.value(), text(&w.name_loc()))
        } else {
            let w = node.as_constant_path_write_node().unwrap();
            (w.value(), node_text(&w.target().as_node()))
        };
        let Some(call) = value.as_call_node() else { return };
        if is_csend(&call) || call.block().is_some() || method_name(&call) != "new" {
            return;
        }
        let Some(recv) = call.receiver() else { return };
        if !helpers::parser_parent::is_top_const(&recv, "Class") {
            return;
        }
        let args = call_args(&call);
        let [arg] = args.as_slice() else { return };
        if arg.as_constant_read_node().is_none() && arg.as_constant_path_node().is_none() {
            return;
        }
        let parent_src = node_text(arg);
        if allowed(parent_src) {
            return;
        }
        let loc = node.location();
        let (s, e) = (loc.start_offset(), loc.end_offset());
        let indent = " ".repeat(cx.src.column(s));
        let replacement = format!("class {name} < {parent_src}\n{indent}end");
        let msg = "Use the `class` keyword instead of `Class.new` to define an empty class.";
        cx.add_fix(s, e, msg, |c| c.replace(s, e, &replacement));
    }
}
