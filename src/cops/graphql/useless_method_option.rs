use crate::helpers::graphql::{field_name, find_method_definition, is_pair, kwarg, schema_member_body};
use crate::helpers::thread_safety::each_node;
use crate::prelude::*;

pub const NAME: &str = "GraphQL/UselessMethodOption";
pub static COP: UselessMethodOption = UselessMethodOption;
pub struct UselessMethodOption;

/// `def_node_search ... "(pair (sym <key>) ...)"` over the send (its arguments), first in pre-order.
fn first_pair(call: &ruby_prism::CallNode, key: &str, target_ruby: f64) -> Option<(usize, usize)> {
    send_args(call)
        .iter()
        .flat_map(|a| each_node(a))
        .find(|n| is_pair(n, key, target_ruby))
        .map(|n| helpers::node_types::range(&n))
}

impl Cop for UselessMethodOption {
    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE]
    }

    fn restrict_on_send(&self) -> &'static [&'static str] {
        &["field"]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let call = node.as_call_node().unwrap();
        let t = cx.src.target_ruby;
        let Some(name) = field_name(&call, t) else { return };
        if let Some(resolver) = kwarg(&call, "resolver", t) {
            let resolver = node_text(&resolver.value()).to_string();
            for key in ["resolver_method", "method"] {
                if let Some((s, e)) = first_pair(&call, key, t) {
                    let msg = format!("Remove `{key}:`, it has no effect: `resolver: {resolver}` always takes precedence.");
                    cx.add(s, e, msg);
                }
            }
            return;
        }
        let Some((s, e)) = first_pair(&call, "method", t) else { return };
        let body = schema_member_body(cx.ancestors);
        if find_method_definition(&body, &name).is_some() {
            let msg =
                format!("Remove `method:`, it has no effect: `def {name}` on the type always takes precedence.");
            cx.add(s, e, msg);
        }
    }
}
