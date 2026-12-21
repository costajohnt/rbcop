//! `statement?` of Style/GuardClause and Style/IdenticalConditionalBranches: whether other
//! statements can stand next to a node.

use crate::helpers::parser_parent::{is_ternary, parser_parent_index};
use crate::prelude::*;

/// `statement?` of the node whose Prism ancestors are `ancestors` and which starts at `start`.
/// `modifier_body`: the body of a modifier `if`/`while` counts (GuardClause only).
pub fn is_statement(ancestors: &[Node], start: usize, modifier_body: bool) -> bool {
    let Some(p) = parser_parent_index(ancestors, ancestors.len()) else { return true };
    let parent = &ancestors[p];
    let not_at = |n: Node| n.location().start_offset() != start;
    match parent {
        // `begin`, `kwbegin`, `ensure`, and a non-modifier `rescue` / `resbody`.
        Node::StatementsNode { .. }
        | Node::ParenthesesNode { .. }
        | Node::EmbeddedStatementsNode { .. }
        | Node::BeginNode { .. }
        | Node::RescueNode { .. }
        | Node::EnsureNode { .. }
        | Node::BlockNode { .. }
        | Node::LambdaNode { .. }
        | Node::ModuleNode { .. } => true,
        Node::ClassNode { .. } => modifier_body || parent.as_class_node().unwrap().superclass().is_none_or(not_at),
        Node::SingletonClassNode { .. } => {
            modifier_body || not_at(parent.as_singleton_class_node().unwrap().expression())
        }
        Node::DefNode { .. } => parent.as_def_node().unwrap().equal_loc().is_none(),
        Node::IfNode { .. } => {
            let i = parent.as_if_node().unwrap();
            // An `elsif` has no `end` of its own either, but is not a modifier.
            let modifier = i.end_keyword_loc().is_none() && i.if_keyword_loc().is_some_and(|k| k.as_slice() == b"if");
            !is_ternary(parent) && not_at(i.predicate()) && (modifier_body || !modifier)
        }
        Node::UnlessNode { .. } => {
            let u = parent.as_unless_node().unwrap();
            not_at(u.predicate()) && (modifier_body || u.end_keyword_loc().is_some())
        }
        Node::WhileNode { .. } => {
            let w = parent.as_while_node().unwrap();
            not_at(w.predicate()) && (modifier_body || w.end_keyword_loc().is_some())
        }
        Node::UntilNode { .. } => {
            let u = parent.as_until_node().unwrap();
            not_at(u.predicate()) && (modifier_body || u.end_keyword_loc().is_some())
        }
        Node::WhenNode { .. } => parent.as_when_node().unwrap().statements().is_some_and(|s| !not_at(s.as_node())),
        Node::InNode { .. } => parent.as_in_node().unwrap().statements().is_some_and(|s| !not_at(s.as_node())),
        Node::ForNode { .. } => parent.as_for_node().unwrap().statements().is_some_and(|s| !not_at(s.as_node())),
        Node::CaseNode { .. } => parent.as_case_node().unwrap().predicate().is_none_or(not_at),
        Node::CaseMatchNode { .. } => parent.as_case_match_node().unwrap().predicate().is_none_or(not_at),
        _ => false,
    }
}
