use crate::prelude::*;

pub const NAME: &str = "RSpec/Output";
pub static COP: Output = Output;
pub struct Output;

/// `parent.respond_to?(:modifier_form?) && parent.modifier_form?`
fn modifier_form(n: &Node) -> bool {
    match n {
        Node::IfNode { .. } => {
            let i = n.as_if_node().unwrap();
            i.if_keyword_loc().is_some() && i.end_keyword_loc().is_none()
        }
        Node::UnlessNode { .. } => n.as_unless_node().unwrap().end_keyword_loc().is_none(),
        Node::WhileNode { .. } => n.as_while_node().unwrap().end_keyword_loc().is_none(),
        Node::UntilNode { .. } => n.as_until_node().unwrap().end_keyword_loc().is_none(),
        _ => false,
    }
}

/// Whether the node sits directly in a pattern guard (`in x if p`), parser's `if_guard`.
fn is_guard_statement(ancestors: &[Node]) -> bool {
    let guard = ancestors.iter().rposition(|a| matches!(a, Node::IfNode { .. } | Node::UnlessNode { .. }));
    guard.is_some_and(|i| is_pattern_guard(&ancestors[i], &ancestors[..i]))
}

impl Cop for Output {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let call = node.as_call_node().unwrap();
        if is_csend(&call) || helpers::rspec::block_of(&call).is_some() {
            return;
        }
        let name = method_name(&call);
        let output = match call.receiver() {
            // (send nil? KERNEL_METHODS ...)
            // [(send nil? KERNEL_METHODS ...) !(send nil? :p)]
            None => {
                matches!(name, "ap" | "p" | "pp" | "pretty_print" | "print" | "puts")
                    && !(name == "p" && send_args(&call).is_empty())
            }
            // (send {(gvar #match_gvar?) (const {nil? cbase} {:STDOUT :STDERR})} IO_METHODS ...)
            Some(r) => {
                matches!(name, "binwrite" | "syswrite" | "write" | "write_nonblock")
                    && (r.as_global_variable_read_node().is_some_and(|g| matches!(g.name().as_slice(), b"$stdout" | b"$stderr"))
                        || helpers::parser_parent::is_top_const(&r, "STDOUT")
                        || helpers::parser_parent::is_top_const(&r, "STDERR"))
            }
        };
        if !output {
            return;
        }
        // node.parent&.call_type?
        let parent = helpers::parser_parent::parser_parent(cx.ancestors);
        if parent.is_some_and(|p| p.as_call_node().is_some()) {
            return;
        }
        let modifier = parent.is_some_and(modifier_form) && !is_guard_statement(cx.ancestors);
        if send_args(&call).iter().any(|a| {
            matches!(kind::of(a), kind::HASH_NODE | kind::KEYWORD_HASH_NODE | kind::BLOCK_ARGUMENT_NODE)
        }) {
            return;
        }
        let (s, e) = send_range(&call);
        cx.add_fix(s, e, "Do not write to stdout in specs.", |c| {
            if !modifier {
                c.remove(s, e);
            }
        });
    }
}
