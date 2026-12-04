use crate::helpers::graphql::{
    field_name, find_method_definition, is_bare, is_conflict_field_name, resolver_method_name, schema_member_body,
};
use crate::helpers::range_help::{Side, Surrounding, range_with_surrounding_space};
use crate::prelude::*;

pub const NAME: &str = "GraphQL/FieldHashKey";
pub static COP: FieldHashKey = FieldHashKey;
pub struct FieldHashKey;

/// `(def _ (args) (send (send nil? :object) :[] ({sym str} $_)))`: the key's `inspect`, and its value.
fn object_index(def: &Node, target_ruby: f64, binary: bool) -> Option<(String, String)> {
    let def = def.as_def_node()?;
    if def.parameters().is_some() {
        return None;
    }
    let stmts = def.body()?.as_statements_node()?.body();
    let [stmt] = &stmts.iter().collect::<Vec<_>>()[..] else { return None };
    let call = stmt.as_call_node()?;
    if method_name(&call) != "[]" || is_csend(&call) || call.block().is_some() {
        return None;
    }
    let object = call.receiver()?.as_call_node()?;
    if !is_bare(&object, "object") || !call_args(&object).is_empty() || object.block().is_some() {
        return None;
    }
    let [key] = &call_args(&call)[..] else { return None };
    if let Some(s) = key.as_symbol_node().filter(|_| !is_parser_dsym(key, target_ruby)) {
        let name = String::from_utf8_lossy(s.unescaped()).into_owned();
        return Some((helpers::ruby_string::symbol_inspect(s.unescaped()), name));
    }
    let s = key.as_string_node().filter(|_| !is_parser_dstr(key))?;
    let inspect = if binary {
        helpers::ruby_string::inspect_binary(s.unescaped())
    } else {
        helpers::ruby_string::inspect(s.unescaped())
    };
    Some((inspect, String::from_utf8_lossy(s.unescaped()).into_owned()))
}

impl Cop for FieldHashKey {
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
        let Some((inspect, key)) = object_index(def, t, cx.src.binary) else { return };
        if is_conflict_field_name(&key) {
            return;
        }
        let last = call_args(&call).last().map(helpers::node_types::range);
        let (ds, de) = helpers::node_types::range(def);
        let (rs, re) = range_with_surrounding_space(cx.src.text, ds, de, Surrounding { side: Side::Left, ..Default::default() });
        let (s, e) = send_range(&call);
        let insert = format!(", hash_key: {inspect}");
        cx.add_fix(s, e, format!("Use hash_key: {inspect}"), |c| {
            if let Some((ls, le)) = last {
                c.insert_after(ls, le, &insert);
            }
            c.remove(rs, re);
        });
    }
}
