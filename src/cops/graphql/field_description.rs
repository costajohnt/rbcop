use crate::helpers::graphql::{field_name, has_description, kwarg};
use crate::prelude::*;

pub const NAME: &str = "GraphQL/FieldDescription";
pub static COP: FieldDescription = FieldDescription;
pub struct FieldDescription;

impl Cop for FieldDescription {
    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE]
    }

    fn restrict_on_send(&self) -> &'static [&'static str] {
        &["field"]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let call = node.as_call_node().unwrap();
        let t = cx.src.target_ruby;
        if field_name(&call, t).is_none() {
            return;
        }
        // Kwargs#resolver_class: the field inherits its resolver's description.
        if ["resolver", "mutation", "subscription"].iter().any(|k| kwarg(&call, k, t).is_some()) {
            return;
        }
        if has_description(&call, t) {
            return;
        }
        let (s, e) = send_range(&call);
        cx.add(s, e, "Missing field description");
    }
}
