use crate::helpers::node_types::range;
use crate::helpers::parser_tokens::{translated_sorted, within};
use crate::prelude::*;

pub const NAME: &str = "Style/RedundantSelfAssignment";
pub static COP: RedundantSelfAssignment = RedundantSelfAssignment;
pub struct RedundantSelfAssignment;

const METHODS_RETURNING_SELF: &[&str] = &[
    "append", "clear", "collect!", "compare_by_identity", "concat", "delete_if", "fill", "initialize_copy", "insert",
    "keep_if", "map!", "merge!", "prepend", "push", "rehash", "replace", "reverse!", "rotate!", "shuffle!", "sort!",
    "sort_by!", "transform_keys!", "transform_values!", "unshift", "update",
];

impl Cop for RedundantSelfAssignment {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[
            kind::LOCAL_VARIABLE_WRITE_NODE,
            kind::INSTANCE_VARIABLE_WRITE_NODE,
            kind::CLASS_VARIABLE_WRITE_NODE,
            kind::GLOBAL_VARIABLE_WRITE_NODE,
            kind::CALL_NODE,
        ]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        if let Some(call) = node.as_call_node() {
            return on_send(cx, &call);
        }
        // on_lvasgn / on_ivasgn / on_cvasgn / on_gvasgn
        let (name, value, op) = if let Some(w) = node.as_local_variable_write_node() {
            (w.name(), w.value(), w.operator_loc())
        } else if let Some(w) = node.as_instance_variable_write_node() {
            (w.name(), w.value(), w.operator_loc())
        } else if let Some(w) = node.as_class_variable_write_node() {
            (w.name(), w.value(), w.operator_loc())
        } else {
            let w = node.as_global_variable_write_node().unwrap();
            (w.name(), w.value(), w.operator_loc())
        };
        let Some(rhs) = value.as_call_node() else { return };
        let method = method_name(&rhs);
        if !METHODS_RETURNING_SELF.contains(&method) {
            return;
        }
        let Some(receiver) = rhs.receiver() else { return };
        let receiver_name = match kind::of(node) {
            kind::LOCAL_VARIABLE_WRITE_NODE => receiver.as_local_variable_read_node().map(|r| r.name()),
            kind::INSTANCE_VARIABLE_WRITE_NODE => receiver.as_instance_variable_read_node().map(|r| r.name()),
            kind::CLASS_VARIABLE_WRITE_NODE => receiver.as_class_variable_read_node().map(|r| r.name()),
            _ => receiver.as_global_variable_read_node().map(|r| r.name()),
        };
        if receiver_name.is_none_or(|r| r.as_slice() != name.as_slice()) {
            return;
        }
        let msg = format!("Redundant self assignment detected. Method `{method}` modifies its receiver in place.");
        remove_prefix(cx, &op, msg, (range(node).0, range(&value).0));
    }
}

/// on_send / on_csend: `foo.bar = foo.bar.concat(baz)`.
fn on_send(cx: &mut Cx, call: &ruby_prism::CallNode) {
    let name = method_name(call);
    // assignment_method?: ends with `=`, not a comparison.
    if !name.ends_with('=') || matches!(name, "==" | "!=" | "===" | "<=" | ">=") {
        return;
    }
    let Some(op) = call.equal_loc() else { return };
    if call.block().is_some() {
        return;
    }
    let args = call_args(call);
    let [arg] = args.as_slice() else { return };
    // (call (call %1 %2) #method_returning_self? ...)
    let Some(inner) = arg.as_call_node() else { return };
    if inner.block().is_some_and(|b| b.as_block_node().is_some()) || !METHODS_RETURNING_SELF.contains(&method_name(&inner)) {
        return;
    }
    let Some(getter) = inner.receiver().and_then(|r| r.as_call_node()) else { return };
    if method_name(&getter) != name.strip_suffix('=').unwrap() || getter.arguments().is_some() || getter.block().is_some() {
        return;
    }
    let same_receiver = match (call.receiver(), getter.receiver()) {
        (None, None) => true,
        (Some(a), Some(b)) => helpers::node_equality::same(cx.src, range(&a), range(&b)),
        _ => false,
    };
    if !same_receiver {
        return;
    }
    let msg = format!(
        "Redundant self assignment detected. Method `{}` modifies its receiver in place.",
        method_name(&inner)
    );
    remove_prefix(cx, &op, msg, (call.location().start_offset(), range(arg).0));
}

/// Reports `op` and removes everything before the right side, unless that would drop a comment or
/// a heredoc (`unsafe_prefix?`).
fn remove_prefix(cx: &mut Cx, op: &ruby_prism::Location, msg: String, (start, end): (usize, usize)) {
    let src = cx.src;
    let single_line = src.line_of(start) == src.line_of(end);
    let keep = (!single_line || src.slice(start, end).contains("<<"))
        && within(&translated_sorted(src), start, end).iter().any(|t| match t.kind {
            crate::token_kind::PM_TOKEN_STRING_BEGIN => src.slice(t.start, t.end).starts_with("<<"),
            crate::token_kind::PM_TOKEN_STRING_END | crate::token_kind::PM_TOKEN_COMMENT => true,
            _ => false,
        });
    cx.add_fix(op.start_offset(), op.end_offset(), msg, |c| {
        if !keep {
            c.remove(start, end);
        }
    });
}
