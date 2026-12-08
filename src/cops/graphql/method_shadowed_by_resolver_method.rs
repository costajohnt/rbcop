use crate::helpers::graphql::{
    field_name, find_method_definition, kwarg, resolver_method_option, schema_member_body, sym_value,
};
use crate::prelude::*;

pub const NAME: &str = "GraphQL/MethodShadowedByResolverMethod";
pub static COP: MethodShadowedByResolverMethod = MethodShadowedByResolverMethod;
pub struct MethodShadowedByResolverMethod;

impl Cop for MethodShadowedByResolverMethod {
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
        let body = schema_member_body(cx.ancestors);
        let resolver_method = resolver_method_option(&call, t);
        let name_loc = |def: &Node| {
            let l = def.as_def_node().unwrap().name_loc();
            (l.start_offset(), l.end_offset())
        };
        if let Some(resolver) = kwarg(&call, "resolver", t) {
            let msg = format!(
                "Remove this method, it is never called: `resolver: {}` resolves this field instead.",
                node_text(&resolver.value())
            );
            let method = kwarg(&call, "method", t).and_then(|p| sym_value(&p.value(), t));
            let mut candidates: Vec<String> = Vec::new();
            for c in [Some(name), resolver_method, method].into_iter().flatten() {
                if !candidates.contains(&c) {
                    candidates.push(c);
                }
            }
            for c in candidates {
                if let Some(def) = find_method_definition(&body, &c) {
                    let (s, e) = name_loc(def);
                    cx.add(s, e, msg.clone());
                }
            }
            return;
        }
        let Some(resolver_method) = resolver_method.filter(|r| *r != name) else { return };
        if let Some(def) = find_method_definition(&body, &name) {
            let (s, e) = name_loc(def);
            cx.add(
                s,
                e,
                format!(
                    "Remove this method, it is never called: `resolver_method: :{resolver_method}` is called instead."
                ),
            );
        }
    }
}
