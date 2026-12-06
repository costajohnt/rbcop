use crate::helpers::graphql::{class_full_name, field_name, is_nested_class, kwarg, walk};
use crate::prelude::*;
use std::collections::HashSet;

pub const NAME: &str = "GraphQL/FieldUniqueness";
pub static COP: FieldUniqueness = FieldUniqueness;
pub struct FieldUniqueness;

impl Cop for FieldUniqueness {
    fn kinds(&self) -> &'static [usize] {
        &[kind::CLASS_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        if is_nested_class(cx.ancestors) {
            return;
        }
        let t = cx.src.target_ruby;
        let mut seen: HashSet<(String, String)> = HashSet::new();
        let mut offenses = Vec::new();
        walk(node, &mut |n, anc| {
            let Some(call) = n.as_call_node() else { return };
            let Some(name) = field_name(&call, t) else { return };
            // `(pair ... false)` on the camelize: keyword
            let non_camelized = kwarg(&call, "camelize", t).is_some_and(|p| p.value().as_false_node().is_some());
            let name = if non_camelized { format!("{name}:non-camelized") } else { name };
            if !seen.insert((class_full_name(anc), name.clone())) {
                let msg = format!("Field names should only be defined once per type. Field `{name}` is duplicated.");
                offenses.push((send_range(&call), msg));
            }
        });
        for ((s, e), msg) in offenses {
            cx.add(s, e, msg);
        }
    }
}
