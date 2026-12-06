use crate::helpers::graphql::{argument_name, is_snake_case};
use crate::prelude::*;

pub const NAME: &str = "GraphQL/ArgumentName";
pub static COP: ArgumentName = ArgumentName;
pub struct ArgumentName;

impl Cop for ArgumentName {
    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE]
    }

    fn restrict_on_send(&self) -> &'static [&'static str] {
        &["argument"]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let call = node.as_call_node().unwrap();
        let Some(name) = argument_name(&call, cx.src.target_ruby) else { return };
        if is_snake_case(&name) {
            return;
        }
        let (s, e) = send_range(&call);
        cx.add(s, e, "Use snake_case for argument names");
    }
}
