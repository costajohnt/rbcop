use crate::helpers::graphql::{
    field_name, find_method_definition, is_bare, is_conflict_field_name, kwarg, resolver_method_name,
    schema_member_body,
};
use crate::helpers::range_help::{Side, Surrounding, range_with_surrounding_space};
use crate::prelude::*;

pub const NAME: &str = "GraphQL/FieldMethod";
pub static COP: FieldMethod = FieldMethod;
pub struct FieldMethod;

/// `(def _ (args) (send (send nil? :object) $_))`: the method called on `object`.
fn object_method(def: &Node) -> Option<String> {
    let def = def.as_def_node()?;
    if def.parameters().is_some() {
        return None;
    }
    let stmts = def.body()?.as_statements_node()?.body();
    let [stmt] = &stmts.iter().collect::<Vec<_>>()[..] else { return None };
    let call = stmt.as_call_node()?;
    if is_csend(&call) || call.block().is_some() || call.arguments().is_some() {
        return None;
    }
    let object = call.receiver()?.as_call_node()?;
    if !is_bare(&object, "object") || object.arguments().is_some() || object.block().is_some() {
        return None;
    }
    Some(method_name(&call).to_string())
}

impl Cop for FieldMethod {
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
        let t = cx.src.target_ruby;
        let Some(name) = field_name(&call, t) else { return };
        let body = schema_member_body(cx.ancestors);
        let Some(def) = find_method_definition(&body, &resolver_method_name(&call, &name, t)) else { return };
        let Some(method) = object_method(def) else { return };
        if is_conflict_field_name(&method) || kwarg(&call, "method", t).is_some() {
            return;
        }
        let last = call_args(&call).last().map(helpers::node_types::range);
        let (ds, de) = helpers::node_types::range(def);
        let (rs, re) =
            range_with_surrounding_space(cx.src.text, ds, de, Surrounding { side: Side::Left, ..Default::default() });
        let (s, e) = send_range(&call);
        let insert = format!(", method: :{method}");
        cx.add_fix(s, e, format!("Use method: :{method}"), |c| {
            if let Some((ls, le)) = last {
                c.insert_after(ls, le, &insert);
            }
            c.remove(rs, re);
        });
    }
}
