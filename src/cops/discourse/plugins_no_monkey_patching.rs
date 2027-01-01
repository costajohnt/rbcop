use crate::helpers::discourse as d;
use crate::prelude::*;

pub const NAME: &str = "Discourse/Plugins/NoMonkeyPatching";
pub static COP: NoMonkeyPatching = NoMonkeyPatching;
pub struct NoMonkeyPatching;

/// `(const _ /Serializer$/)`
fn is_serializer(node: &Node) -> bool {
    d::const_short_name(node).is_some_and(|n| n.ends_with("Serializer"))
}

impl Cop for NoMonkeyPatching {
    fn kinds(&self) -> &'static [usize] {
        static KINDS: LazyLock<Vec<usize>> =
            LazyLock::new(|| d::SEND_KINDS.iter().copied().chain([kind::CLASS_NODE]).collect());
        &KINDS
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        if let Some(class) = node.as_class_node() {
            let path = class.constant_path();
            // `(class (const (cbase) _) ...)`
            let existing = path.as_constant_path_node().is_some_and(|p| p.parent().is_none());
            if existing && d::in_plugin_rb(cx) {
                let (s, e) = helpers::node_types::range(node);
                let msg = if is_serializer(&path) {
                    "Don’t reopen serializers. Instead, use `add_to_serializer`."
                } else {
                    "Don’t reopen existing classes. Instead, create a mixin and use `prepend`."
                };
                cx.add(s, e, msg);
            }
            return;
        }
        let Some(send) = d::on_send(cx, node).filter(|s| s.is(&["class_eval"])) else { return };
        let msg = if send.receiver.as_ref().is_some_and(is_serializer) {
            "Don’t call `class_eval` on a serializer. If you’re adding new methods, use `add_to_serializer`. Otherwise, create a mixin and use `prepend`."
        } else {
            "Don’t call `class_eval`. Instead, create a mixin and use `prepend`."
        };
        cx.add(send.range.0, send.range.1, msg);
    }
}
