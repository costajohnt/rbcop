use crate::helpers::graphql::{argument_name, body_children};
use crate::prelude::*;

pub const NAME: &str = "GraphQL/ExtractInputType";
pub static COP: ExtractInputType = ExtractInputType;
pub struct ExtractInputType;

impl Cop for ExtractInputType {
    fn kinds(&self) -> &'static [usize] {
        &[kind::CLASS_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let class = node.as_class_node().unwrap();
        let t = cx.src.target_ruby;
        // SchemaMember#body: the class's statements; an `argument` with a block is a `block`, not one.
        let arguments: Vec<(usize, usize)> = body_children(class.body())
            .iter()
            .filter_map(|n| n.as_call_node())
            .filter(|c| c.block().and_then(|b| b.as_block_node()).is_none() && argument_name(c, t).is_some())
            .map(|c| send_range(&c))
            .collect();
        let excess = arguments.len() as i64 - cx.cfg.int("MaxArguments").unwrap_or(0);
        if excess <= 0 {
            return;
        }
        for &(s, e) in &arguments[arguments.len() - excess as usize..] {
            cx.add(s, e, "Consider moving arguments to a new input type");
        }
    }
}
