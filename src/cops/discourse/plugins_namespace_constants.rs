use crate::helpers::discourse as d;
use crate::prelude::*;

pub const NAME: &str = "Discourse/Plugins/NamespaceConstants";
pub static COP: NamespaceConstants = NamespaceConstants;
pub struct NamespaceConstants;

impl Cop for NamespaceConstants {
    fn kinds(&self) -> &'static [usize] {
        &[
            kind::CONSTANT_WRITE_NODE,
            kind::CONSTANT_PATH_WRITE_NODE,
            kind::CONSTANT_TARGET_NODE,
            kind::CONSTANT_PATH_TARGET_NODE,
            kind::CONSTANT_OR_WRITE_NODE,
            kind::CONSTANT_AND_WRITE_NODE,
            kind::CONSTANT_OPERATOR_WRITE_NODE,
            kind::CONSTANT_PATH_OR_WRITE_NODE,
            kind::CONSTANT_PATH_AND_WRITE_NODE,
            kind::CONSTANT_PATH_OPERATOR_WRITE_NODE,
        ]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        if d::inside_namespace(cx.ancestors) {
            return;
        }
        // The `casgn` of `A ||= 1` is `A` alone.
        let target = match node {
            Node::ConstantOrWriteNode { .. } => Some(node.as_constant_or_write_node().unwrap().name_loc()),
            Node::ConstantAndWriteNode { .. } => Some(node.as_constant_and_write_node().unwrap().name_loc()),
            Node::ConstantOperatorWriteNode { .. } => Some(node.as_constant_operator_write_node().unwrap().name_loc()),
            Node::ConstantPathOrWriteNode { .. } => {
                Some(node.as_constant_path_or_write_node().unwrap().target().location())
            }
            Node::ConstantPathAndWriteNode { .. } => {
                Some(node.as_constant_path_and_write_node().unwrap().target().location())
            }
            Node::ConstantPathOperatorWriteNode { .. } => {
                Some(node.as_constant_path_operator_write_node().unwrap().target().location())
            }
            _ => None,
        };
        let loc = target.unwrap_or_else(|| node.location());
        cx.add(loc.start_offset(), loc.end_offset(), "Don’t define constants outside a class or a module.");
    }
}
