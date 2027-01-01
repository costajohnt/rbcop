use crate::helpers::discourse as d;
use crate::prelude::*;

pub const NAME: &str = "Discourse/Services/MutableAttributeDefault";
pub static COP: MutableAttributeDefault = MutableAttributeDefault;
pub struct MutableAttributeDefault;

impl Cop for MutableAttributeDefault {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::CLASS_NODE, kind::CALL_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        // @service stays set for the rest of the file once a service class is seen.
        if let Some(class) = node.as_class_node() {
            if d::includes_service_base(&class) {
                *cx.state::<bool>() = true;
            }
            return;
        }
        let call = node.as_call_node().unwrap();
        if call.receiver().is_some() || method_name(&call) != "attribute" || !*cx.state::<bool>() {
            return;
        }
        // `(send nil? :attribute _ ... (hash <(pair (sym :default) ${hash array}) ...>))`, but not
        // `(send nil? :attribute _ (sym :array) ...)`
        let args = send_args(&call);
        if args.len() < 2 || d::is_sym(cx, &args[1], "array") {
            return;
        }
        let Some(default) = d::pairs(&args[args.len() - 1])
            .iter()
            .filter(|p| d::is_sym(cx, &p.key(), "default"))
            .map(|p| p.value())
            .find(|v| matches!(v, Node::HashNode { .. } | Node::ArrayNode { .. }))
        else {
            return;
        };
        let (s, e) = helpers::node_types::range(&default);
        let new = format!("-> {{ {} }}", cx.src.slice(s, e));
        let msg = format!(
            "Mutable `default: {}` is shared across all instances; wrap it in a proc: `{new}`.",
            cx.src.slice(s, e)
        );
        cx.add_fix(s, e, msg, |c| c.replace(s, e, &new));
    }
}
