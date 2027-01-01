use crate::helpers::discourse as d;
use crate::prelude::*;

pub const NAME: &str = "Discourse/Plugins/NamespaceMethods";
pub static COP: NamespaceMethods = NamespaceMethods;
pub struct NamespaceMethods;

impl Cop for NamespaceMethods {
    fn kinds(&self) -> &'static [usize] {
        &[kind::DEF_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        // on_def only: `def self.x` is a `defs`.
        if node.as_def_node().unwrap().receiver().is_none() && !d::inside_namespace(cx.ancestors) {
            let (s, e) = helpers::node_types::range(node);
            cx.add(s, e, "Don’t define methods outside a class or a module.");
        }
    }
}
