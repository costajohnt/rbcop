use crate::helpers::const_name::const_name;
use crate::helpers::graphql::{is_bare, kwargs, sym_value};
use crate::prelude::*;

pub const NAME: &str = "GraphQL/DisallowedTypes";
pub static COP: DisallowedTypes = DisallowedTypes;
pub struct DisallowedTypes;

/// `each_const_in`: a const, or the consts of a (nested) array.
fn each_const<'pr>(node: Node<'pr>, out: &mut Vec<Node<'pr>>) {
    if node.as_constant_read_node().is_some() || node.as_constant_path_node().is_some() {
        out.push(node);
    } else if let Some(a) = node.as_array_node() {
        for e in a.elements().iter() {
            each_const(e, out);
        }
    }
}

/// `value.to_s.strip` of a configured reason.
fn reason(v: &Value) -> String {
    let s = match v {
        Value::Null => String::new(),
        other => other.as_string().unwrap_or_default(),
    };
    s.trim_matches(|c: char| c.is_ascii_whitespace() || c == '\0').to_string()
}

impl Cop for DisallowedTypes {
    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE]
    }

    fn restrict_on_send(&self) -> &'static [&'static str] {
        &["field", "argument"]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let call = node.as_call_node().unwrap();
        let types: Vec<(String, Value)> = match cx.cfg.get("Types") {
            Some(Value::Map(m)) => m.0.clone(),
            _ => Vec::new(),
        };
        if types.is_empty() || !(is_bare(&call, "field") || is_bare(&call, "argument")) {
            return;
        }
        let t = cx.src.target_ruby;
        let mut consts = Vec::new();
        if let Some(second) = send_args(&call).into_iter().nth(1) {
            each_const(second, &mut consts);
        }
        // `(hash <(pair (sym :type) $_) ...>)` as the last argument
        if let Some(pair) = kwargs(&call).into_iter().filter_map(|n| n.as_assoc_node()).find(|p| {
            sym_value(&p.key(), t).is_some_and(|k| k == "type")
        }) {
            each_const(pair.value(), &mut consts);
        }
        for c in consts {
            let Some(written) = const_name(&c) else { continue };
            let Some((configured, value)) =
                types.iter().find(|(k, _)| written == *k || written.ends_with(&format!("::{k}")))
            else {
                continue;
            };
            let reason = reason(value);
            let msg = if reason.is_empty() {
                format!("`{configured}` is not allowed as a field or argument type.")
            } else {
                format!("`{configured}` is not allowed as a field or argument type. {reason}")
            };
            let (s, e) = helpers::node_types::range(&c);
            cx.add(s, e, msg);
        }
    }
}
