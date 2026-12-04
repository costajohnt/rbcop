use crate::helpers::graphql::{is_bare, is_pair, kwargs, sym_value};
use crate::helpers::node_types::plain_block_params;
use crate::prelude::*;

pub const NAME: &str = "GraphQL/PrepareMethod";
pub static COP: PrepareMethod = PrepareMethod;
pub struct PrepareMethod;

/// `{ const | block }`: a constant, a lambda literal or a call with a block (not numblock/itblock).
fn const_or_block(node: &Node) -> bool {
    match node {
        Node::ConstantReadNode { .. } | Node::ConstantPathNode { .. } => true,
        Node::LambdaNode { .. } => plain_block_params(node.as_lambda_node().unwrap().parameters()),
        _ => node
            .as_call_node()
            .and_then(|c| c.block())
            .and_then(|b| b.as_block_node())
            .is_some_and(|b| plain_block_params(b.parameters())),
    }
}

impl Cop for PrepareMethod {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE]
    }

    fn restrict_on_send(&self) -> &'static [&'static str] {
        &["argument", "public_argument"]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let call = node.as_call_node().unwrap();
        if !(is_bare(&call, "argument") || is_bare(&call, "public_argument")) {
            return;
        }
        let t = cx.src.target_ruby;
        // `(hash ... (pair (sym :prepare) $_))`: the hash's last element is the prepare: pair.
        let Some(pair) = kwargs(&call).pop().filter(|p| is_pair(p, "prepare", t)) else { return };
        let value = pair.as_assoc_node().unwrap().value();
        let style = cx.cfg.str("EnforcedStyle").map(str::to_string);
        let (vs, ve) = helpers::node_types::range(&value);
        if const_or_block(&value) {
            let msg = match style.as_deref() {
                Some("symbol") => "Avoid using prepare lambdas, use prepare: :method_name instead.",
                Some("string") => "Avoid using prepare lambdas, use prepare: \"method_name\" instead.",
                _ => "Avoid using prepare lambdas, use prepare: :method_name or prepare: \"method_name\" instead.",
            };
            cx.add_with(vs, ve, msg, false);
        }
        let (s, e) = send_range(&call);
        let source = &cx.src.text[s..e];
        let (msg, from, to) = match style.as_deref() {
            Some("symbol") => {
                let Some(name) = value.as_string_node().filter(|_| !is_parser_dstr(&value)) else { return };
                let name = String::from_utf8_lossy(name.unescaped()).into_owned();
                (format!("Avoid using prepare string, use prepare: :{name} instead."), format!("\"{name}\""), format!(":{name}"))
            }
            Some("string") => {
                let Some(name) = sym_value(&value, t) else { return };
                (format!("Avoid using prepare symbols, use prepare: \"{name}\" instead."), format!(":{name}"), format!("\"{name}\""))
            }
            _ => return,
        };
        let fixed = source.replacen(&format!("prepare: {from}"), &format!("prepare: {to}"), 1);
        cx.add_fix(vs, ve, msg, |c| c.replace(s, e, &fixed));
    }
}
