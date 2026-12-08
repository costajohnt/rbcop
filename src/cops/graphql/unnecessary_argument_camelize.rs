use crate::helpers::graphql::{argument_name, kwarg, underscore_parts};
use crate::prelude::*;

pub const NAME: &str = "GraphQL/UnnecessaryArgumentCamelize";
pub static COP: UnnecessaryArgumentCamelize = UnnecessaryArgumentCamelize;
pub struct UnnecessaryArgumentCamelize;

impl Cop for UnnecessaryArgumentCamelize {
    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE]
    }

    fn restrict_on_send(&self) -> &'static [&'static str] {
        &["argument"]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let call = node.as_call_node().unwrap();
        let t = cx.src.target_ruby;
        let Some(name) = argument_name(&call, t) else { return };
        if underscore_parts(&name) < 2 && kwarg(&call, "camelize", t).is_some() {
            let (s, e) = send_range(&call);
            cx.add(s, e, "Unnecessary argument camelize");
        }
    }
}
