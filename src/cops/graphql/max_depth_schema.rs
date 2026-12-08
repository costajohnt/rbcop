use crate::helpers::graphql::{contains_bare_call, is_nested_class};
use crate::prelude::*;

pub const NAME: &str = "GraphQL/MaxDepthSchema";
pub static COP: MaxDepthSchema = MaxDepthSchema;
pub struct MaxDepthSchema;

impl Cop for MaxDepthSchema {
    fn kinds(&self) -> &'static [usize] {
        &[kind::CLASS_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        if is_nested_class(cx.ancestors) || contains_bare_call(node, "max_depth") {
            return;
        }
        let loc = node.location();
        cx.add(loc.start_offset(), loc.end_offset(), "max_depth should be configured for schema.");
    }
}
