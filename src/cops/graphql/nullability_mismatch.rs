use crate::helpers::graphql::{
    field_name, is_bare, is_pair, is_sorbet_signature, kwarg, kwargs, left_siblings, resolver_method_name, walk,
};
use crate::helpers::thread_safety::each_node;
use crate::prelude::*;

pub const NAME: &str = "GraphQL/NullabilityMismatch";
pub static COP: NullabilityMismatch = NullabilityMismatch;
pub struct NullabilityMismatch;

/// `(const {nil? cbase} :<name>)`
fn top_const(node: &Node, name: &str) -> bool {
    helpers::parser_parent::is_top_const(node, name)
}

/// `(send (const {nil? cbase} :T) :<method> ...)`
fn t_call<'pr>(node: &Node<'pr>, method: &str) -> Option<ruby_prism::CallNode<'pr>> {
    node.as_call_node().filter(|c| {
        !is_csend(c) && method_name(c) == method && c.receiver().is_some_and(|r| top_const(&r, "T"))
    })
}

/// nilable_type?: `T.nilable(...)`, or `T.any(...)` with a `NilClass` member.
fn nilable_type(node: &Node) -> bool {
    t_call(node, "nilable").is_some()
        || t_call(node, "any").is_some_and(|c| send_args(&c).iter().any(|a| top_const(a, "NilClass")))
}

/// nilable_signature?: a `returns` call in the signature whose first argument is nilable.
fn nilable_signature(sig: &Node) -> bool {
    each_node(sig).iter().skip(1).any(|n| {
        n.as_call_node().is_some_and(|c| {
            !is_csend(&c) && method_name(&c) == "returns" && send_args(&c).first().is_some_and(nilable_type)
        })
    })
}

/// `node.each_ancestor(:class, :module).first == owner`: no class or module between.
fn owned(ancestors: &[Node]) -> bool {
    !ancestors.iter().skip(1).any(|a| a.as_class_node().is_some() || a.as_module_node().is_some())
}

impl Cop for NullabilityMismatch {
    fn kinds(&self) -> &'static [usize] {
        &[kind::CLASS_NODE, kind::MODULE_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let t = cx.src.target_ruby;
        // resolver method name => (field name, send range), first field wins
        let mut fields: Vec<(String, String, (usize, usize))> = Vec::new();
        let mut defs: Vec<(String, usize)> = Vec::new();
        walk(node, &mut |n, anc| {
            if anc.is_empty() || !owned(anc) {
                return;
            }
            if let Some(d) = n.as_def_node().filter(|d| d.receiver().is_none()) {
                defs.push((String::from_utf8_lossy(d.name().as_slice()).into_owned(), d.location().start_offset()));
                return;
            }
            let Some(call) = n.as_call_node().filter(|c| is_bare(c, "field")) else { return };
            let Some(name) = field_name(&call, t) else { return };
            // `(hash <(pair (sym :null) (false)) ...>)` as the last argument
            let non_null = kwargs(&call).iter().any(|p| {
                is_pair(p, "null", t) && p.as_assoc_node().unwrap().value().as_false_node().is_some()
            });
            if !non_null || kwarg(&call, "resolver", t).is_some() {
                return;
            }
            let key = resolver_method_name(&call, &name, t);
            if !fields.iter().any(|(k, _, _)| *k == key) {
                fields.push((key, name, send_range(&call)));
            }
        });
        if fields.is_empty() {
            return;
        }
        let siblings = left_siblings(node);
        for (def_name, start) in defs {
            let Some((_, field, (s, e))) = fields.iter().find(|(k, _, _)| *k == def_name) else { continue };
            let sig = siblings.iter().find(|(o, _)| *o == start).map(|(_, n)| n).filter(|n| is_sorbet_signature(n));
            if sig.is_some_and(nilable_signature) {
                let msg = format!(
                    "Field `{field}` is `null: false` but its resolver signature returns a nilable type, so a nil resolves to an invalid null error."
                );
                cx.add(*s, *e, msg);
            }
        }
    }
}
