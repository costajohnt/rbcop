use crate::helpers::graphql::{contains_bare_call, is_nested_class};
use crate::prelude::*;

pub const NAME: &str = "GraphQL/MaxComplexitySchema";
pub static COP: MaxComplexitySchema = MaxComplexitySchema;
pub struct MaxComplexitySchema;

impl Cop for MaxComplexitySchema {
    fn kinds(&self) -> &'static [usize] {
        &[kind::CLASS_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        if is_nested_class(cx.ancestors) || contains_bare_call(node, "max_complexity") {
            return;
        }
        let loc = node.location();
        cx.add(loc.start_offset(), loc.end_offset(), "max_complexity should be configured for schema.");
    }
}
