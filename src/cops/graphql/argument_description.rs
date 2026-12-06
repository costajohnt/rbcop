use crate::helpers::graphql::{argument_name, has_description};
use crate::prelude::*;

pub const NAME: &str = "GraphQL/ArgumentDescription";
pub static COP: ArgumentDescription = ArgumentDescription;
pub struct ArgumentDescription;

impl Cop for ArgumentDescription {
    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE]
    }

    fn restrict_on_send(&self) -> &'static [&'static str] {
        &["argument"]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let call = node.as_call_node().unwrap();
        if argument_name(&call, cx.src.target_ruby).is_none() || has_description(&call, cx.src.target_ruby) {
            return;
        }
        let (s, e) = send_range(&call);
        cx.add(s, e, "Missing argument description");
    }
}
