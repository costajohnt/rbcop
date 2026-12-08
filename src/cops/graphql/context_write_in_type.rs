use crate::helpers::graphql::is_bare;
use crate::prelude::*;

pub const NAME: &str = "GraphQL/ContextWriteInType";
pub static COP: ContextWriteInType = ContextWriteInType;
pub struct ContextWriteInType;

impl Cop for ContextWriteInType {
    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE]
    }

    fn restrict_on_send(&self) -> &'static [&'static str] {
        &["[]=", "merge!", "store"]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let call = node.as_call_node().unwrap();
        // (send (send nil? :context) {:[]= :merge! :store} ...)
        let context = call.receiver().and_then(|r| r.as_call_node()).is_some_and(|r| {
            is_bare(&r, "context") && send_args(&r).is_empty() && r.block().is_none()
        });
        if !context || is_csend(&call) {
            return;
        }
        let (s, e) = send_range(&call);
        cx.add(
            s,
            e,
            "Avoid writing to `context` in GraphQL types. Mutating shared state can lead to unexpected behavior.",
        );
    }
}
