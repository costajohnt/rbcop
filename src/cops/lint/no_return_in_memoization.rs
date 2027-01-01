use crate::helpers::sorbet_rbs_assertion::descendants;
use crate::prelude::*;
use std::collections::HashSet;

pub const NAME: &str = "Lint/NoReturnInMemoization";
pub static COP: NoReturnInMemoization = NoReturnInMemoization;
pub struct NoReturnInMemoization;

const MSG: &str = "Do not `return` in `begin..end` blocks in instance variable assignment contexts.";

/// The `return`s reported so far: two of the cop's callbacks can reach the same one
/// (`@a = (@b ||= begin; return; end)`), and RuboCop keeps one offense per range.
#[derive(Default)]
struct Reported(HashSet<(usize, usize)>);

impl Cop for NoReturnInMemoization {
    fn kinds(&self) -> &'static [usize] {
        &[
            // on_or_asgn and on_and_asgn: whatever the target, despite the cop's name.
            kind::LOCAL_VARIABLE_OR_WRITE_NODE,
            kind::INSTANCE_VARIABLE_OR_WRITE_NODE,
            kind::CLASS_VARIABLE_OR_WRITE_NODE,
            kind::GLOBAL_VARIABLE_OR_WRITE_NODE,
            kind::CONSTANT_OR_WRITE_NODE,
            kind::CONSTANT_PATH_OR_WRITE_NODE,
            kind::CALL_OR_WRITE_NODE,
            kind::INDEX_OR_WRITE_NODE,
            kind::LOCAL_VARIABLE_AND_WRITE_NODE,
            kind::INSTANCE_VARIABLE_AND_WRITE_NODE,
            kind::CLASS_VARIABLE_AND_WRITE_NODE,
            kind::GLOBAL_VARIABLE_AND_WRITE_NODE,
            kind::CONSTANT_AND_WRITE_NODE,
            kind::CONSTANT_PATH_AND_WRITE_NODE,
            kind::CALL_AND_WRITE_NODE,
            kind::INDEX_AND_WRITE_NODE,
            // on_op_asgn, only for an instance variable, and on_ivasgn.
            kind::INSTANCE_VARIABLE_OPERATOR_WRITE_NODE,
            kind::INSTANCE_VARIABLE_WRITE_NODE,
        ]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        // `node.each_node(:kwbegin)`, then `each_node(:return)` in each: at any depth, also inside
        // a method or block defined there.
        for kwbegin in descendants(node) {
            if kwbegin.as_begin_node().is_none_or(|b| b.begin_keyword_loc().is_none()) {
                continue;
            }
            for ret in descendants(&kwbegin) {
                if ret.as_return_node().is_none() {
                    continue;
                }
                let range = (ret.location().start_offset(), ret.location().end_offset());
                if cx.state::<Reported>().0.insert(range) {
                    cx.add(range.0, range.1, MSG);
                }
            }
        }
    }
}
