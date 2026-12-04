use crate::helpers::graphql::{body_children, is_bare, is_description_method};
use crate::prelude::*;

pub const NAME: &str = "GraphQL/ObjectDescription";
pub static COP: ObjectDescription = ObjectDescription;
pub struct ObjectDescription;

const EXACT_BASES: &[&str] = &["Object", "InputObject", "Union", "Enum", "Scalar"];
const SUFFIX_BASES: &[&str] = &["Mutation", "Subscription", "Resolver"];
const GRAPHQL_NAMESPACES: &[&str] =
    &["Types", "Mutations", "Subscriptions", "Resolvers", "Inputs", "Interfaces", "Unions", "Enums", "Scalars"];
const ROOT_TYPE_NAMES: &[&str] = &["Query", "Mutation", "Subscription"];

/// ConstNode#short_name, for a constant.
fn short_name(node: &Node) -> Option<String> {
    let name = match (node.as_constant_read_node(), node.as_constant_path_node()) {
        (Some(c), _) => c.name().as_slice().to_vec(),
        (_, Some(p)) => p.name()?.as_slice().to_vec(),
        _ => return None,
    };
    Some(String::from_utf8_lossy(&name).into_owned())
}

/// ConstNode#namespace: the scope of `A::B` (None for `B` and `::B`, whose cbase is no const).
fn namespace<'pr>(node: &Node<'pr>) -> Option<Node<'pr>> {
    node.as_constant_path_node()?.parent()
}

struct Opts {
    ignore_root: bool,
    bases: Vec<String>,
    suffixes: Vec<String>,
}

/// `ABSTRACT_BASE_NAME = /\ABase(?:[A-Z]|\z)/`
fn abstract_base(name: &str) -> bool {
    name.strip_prefix("Base").is_some_and(|r| r.is_empty() || r.starts_with(|c: char| c.is_ascii_uppercase()))
}

fn graphql_base(sup: &Node, o: &Opts) -> bool {
    let Some(name) = short_name(sup) else { return false };
    if o.bases.contains(&name) {
        return true;
    }
    if name == "Base" {
        return namespace(sup).and_then(|ns| short_name(&ns)).is_some_and(|n| GRAPHQL_NAMESPACES.contains(&n.as_str()));
    }
    if SUFFIX_BASES.iter().any(|s| name.ends_with(s)) || o.suffixes.iter().any(|s| name.ends_with(s.as_str())) {
        return true;
    }
    EXACT_BASES.contains(&name.strip_prefix("Base").unwrap_or(&name))
}

/// `send_type? && receiver.nil?`: a receiverless call without a block literal.
fn bare_send<'pr>(node: &Node<'pr>, name: &str) -> Option<ruby_prism::CallNode<'pr>> {
    node.as_call_node().filter(|c| is_bare(c, name) && c.block().and_then(|b| b.as_block_node()).is_none())
}

fn root_graphql_name(node: &Node, o: &Opts) -> bool {
    if !o.ignore_root {
        return false;
    }
    let Some(call) = bare_send(node, "graphql_name") else { return false };
    send_args(&call).first().is_some_and(|a| {
        a.as_string_node().filter(|_| !is_parser_dstr(a)).is_some_and(|s| {
            ROOT_TYPE_NAMES.iter().any(|r| r.as_bytes() == s.unescaped())
        })
    })
}

fn interface_include(node: &Node, o: &Opts) -> bool {
    let Some(call) = bare_send(node, "include") else { return false };
    let Some(name) = send_args(&call).first().and_then(short_name) else { return false };
    o.bases.contains(&name) || name.ends_with("Interface") || o.suffixes.iter().any(|s| name.ends_with(s.as_str()))
}

impl Cop for ObjectDescription {
    fn kinds(&self) -> &'static [usize] {
        &[kind::CLASS_NODE, kind::MODULE_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let o = Opts {
            ignore_root: cx.cfg.get("IgnoreRootTypes").is_none_or(|v| !matches!(v, Value::Null | Value::Bool(false))),
            bases: cx.cfg.strings("AdditionalTypeBases"),
            suffixes: cx.cfg.strings("AdditionalTypeBaseSuffixes"),
        };
        let (identifier, body) = match node.as_class_node() {
            Some(c) => (c.constant_path(), c.body()),
            None => {
                let m = node.as_module_node().unwrap();
                (m.constant_path(), m.body())
            }
        };
        let type_name = short_name(&identifier).unwrap_or_default();
        if abstract_base(&type_name) {
            return;
        }
        let children = body_children(body);
        if let Some(class) = node.as_class_node() {
            // graphql_type_class?
            let Some(sup) = class.superclass().filter(|s| short_name(s).is_some()) else { return };
            if namespace(&sup).and_then(|ns| short_name(&ns)).is_some_and(|n| n == "T") || !graphql_base(&sup, &o) {
                return;
            }
            if o.ignore_root && ROOT_TYPE_NAMES.contains(&type_name.as_str()) {
                return;
            }
            if children.iter().any(|c| is_description_method(c, false) || root_graphql_name(c, &o)) {
                return;
            }
        } else {
            let described = children.iter().any(|c| is_description_method(c, false));
            let interface = children.iter().any(|c| interface_include(c, &o));
            if !interface || described {
                return;
            }
        }
        let (s, e) = helpers::node_types::range(&identifier);
        cx.add(s, e, "Missing type description");
    }
}
