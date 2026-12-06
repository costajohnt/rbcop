use crate::helpers::const_name::const_name;
use crate::helpers::graphql::{is_bare, sym_value};
use crate::helpers::thread_safety::each_node;
use crate::prelude::*;

pub const NAME: &str = "GraphQL/NotAuthorizedNodeType";
pub static COP: NotAuthorizedNodeType = NotAuthorizedNodeType;
pub struct NotAuthorizedNodeType;

/// `@parent_modules`: every module and (unignored) class name seen so far in the file.
#[derive(Default)]
struct ParentModules(Vec<String>);

/// `(const (const (const (const nil? :GraphQL) :Types) :Relay) :Node)`
fn is_const_path(node: &Node, names: &[&[u8]]) -> bool {
    let Some((last, rest)) = names.split_last() else { return false };
    if rest.is_empty() {
        return node.as_constant_read_node().is_some_and(|c| c.name().as_slice() == *last);
    }
    node.as_constant_path_node().is_some_and(|p| {
        p.name().is_some_and(|n| n.as_slice() == *last) && p.parent().is_some_and(|q| is_const_path(&q, rest))
    })
}

fn is_relay_node(node: &Node) -> bool {
    is_const_path(node, &[b"GraphQL", b"Types", b"Relay", b"Node"])
}

/// rubocop-ast ConstNode#absolute?: the leftmost segment is `::`.
fn is_absolute(node: &Node) -> bool {
    let mut cur = node.as_constant_path_node();
    while let Some(p) = cur {
        match p.parent() {
            None => return true,
            Some(x) => cur = x.as_constant_path_node(),
        }
    }
    false
}

fn implements_authorization(nodes: &[Node], target_ruby: f64) -> bool {
    nodes.iter().any(|n| {
        // `(:defs (:self) :authorized? ...)`
        if let Some(d) = n.as_def_node()
            && d.name().as_slice() == b"authorized?"
            && d.receiver().is_some_and(|r| r.as_self_node().is_some())
        {
            return true;
        }
        // `(:sclass (:self) `(:def :authorized? ...))`
        if let Some(s) = n.as_singleton_class_node()
            && s.expression().as_self_node().is_some()
            && s.body().is_some_and(|b| {
                each_node(&b).iter().any(|d| {
                    d.as_def_node().is_some_and(|d| d.name().as_slice() == b"authorized?" && d.receiver().is_none())
                })
            })
        {
            return true;
        }
        // `(send nil? {:can_can_action :pundit_role} {nil_type? sym_type?})`
        n.as_call_node().is_some_and(|c| {
            (is_bare(&c, "can_can_action") || is_bare(&c, "pundit_role"))
                && matches!(send_args(&c).as_slice(), [a] if a.as_nil_node().is_some() || sym_value(a, target_ruby).is_some())
        })
    })
}

impl Cop for NotAuthorizedNodeType {
    fn kinds(&self) -> &'static [usize] {
        &[kind::CLASS_NODE, kind::MODULE_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        if let Some(m) = node.as_module_node() {
            let name = const_name(&m.constant_path()).unwrap_or_default();
            cx.state::<ParentModules>().0.push(name);
            return;
        }
        let class = node.as_class_node().unwrap();
        let safe = cx.cfg.strings("SafeBaseClasses");
        if let Some(sup) = class.superclass()
            && let Some(klass) = const_name(&sup)
        {
            let modules = cx.state::<ParentModules>().0.join("::");
            let candidates =
                if is_absolute(&sup) { vec![klass] } else { vec![klass.clone(), format!("{modules}::{klass}")] };
            if candidates.iter().any(|k| safe.contains(k)) {
                return;
            }
        }
        let name = const_name(&class.constant_path()).unwrap_or_default();
        cx.state::<ParentModules>().0.push(name);
        let nodes = each_node(node);
        let implements = nodes.iter().any(|n| {
            n.as_call_node().is_some_and(|c| {
                is_bare(&c, "implements") && matches!(send_args(&c).as_slice(), [a] if is_relay_node(a))
            })
        });
        if implements && !implements_authorization(&nodes, cx.src.target_ruby) {
            let loc = node.location();
            cx.add(
                loc.start_offset(),
                loc.end_offset(),
                ".authorized? should be defined for types implementing Node interface.",
            );
        }
    }
}
