use crate::helpers::graphql::{field_name, is_snake_case};
use crate::helpers::inflector::underscore;
use crate::prelude::*;

pub const NAME: &str = "GraphQL/FieldName";
pub static COP: FieldName = FieldName;
pub struct FieldName;

impl Cop for FieldName {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE]
    }

    fn restrict_on_send(&self) -> &'static [&'static str] {
        &["field"]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let call = node.as_call_node().unwrap();
        let Some(name) = field_name(&call, cx.src.target_ruby) else { return };
        if is_snake_case(&name) {
            return;
        }
        let (s, e) = send_range(&call);
        // `node.source.sub(name, name.underscore)`: the first occurrence of the name in the send.
        let fixed = cx.src.text[s..e].replacen(&name, &underscore(&name), 1);
        cx.add_fix(s, e, "Use snake_case for field names", |c| c.replace(s, e, &fixed));
    }
}
