//! A parser-gem `block` node (`block`, `numblock`, `itblock`), which Prism hangs below the node that
//! owns it: the block of a call or `super`, or the body of a `->` lambda.

use crate::prelude::*;

/// A parser block node seen from its owner (call, super, lambda).
pub struct Block<'pr> {
    /// Parser block range (the whole Prism owner).
    pub range: (usize, usize),
    pub opening: (usize, usize),
    pub closing: (usize, usize),
    pub body: Option<Node<'pr>>,
    /// Plain block (not numblock / itblock).
    pub plain: bool,
    pub method: String,
    /// The owner's send has arguments and no parentheses.
    pub unparenthesized_args: bool,
}

pub fn block_of<'pr>(node: &Node<'pr>) -> Option<Block<'pr>> {
    let range = (node.location().start_offset(), node.location().end_offset());
    if let Some(l) = node.as_lambda_node() {
        return Some(Block {
            range,
            opening: (l.opening_loc().start_offset(), l.opening_loc().end_offset()),
            closing: (l.closing_loc().start_offset(), l.closing_loc().end_offset()),
            plain: l.parameters().is_none_or(|p| p.as_block_parameters_node().is_some()),
            body: l.body(),
            method: "lambda".into(),
            unparenthesized_args: false,
        });
    }
    let (block, method, unparenthesized_args) = if let Some(c) = node.as_call_node() {
        let paren = c.opening_loc().is_some_and(|o| o.as_slice() == b"(");
        (c.block()?.as_block_node()?, method_name(&c).to_string(), !send_args(&c).is_empty() && !paren)
    } else if let Some(s) = node.as_super_node() {
        let has_args = s.arguments().is_some();
        (s.block()?.as_block_node()?, "super".into(), has_args && s.lparen_loc().is_none())
    } else {
        (node.as_forwarding_super_node()?.block()?, "super".into(), false)
    };
    Some(Block {
        range,
        opening: (block.opening_loc().start_offset(), block.opening_loc().end_offset()),
        closing: (block.closing_loc().start_offset(), block.closing_loc().end_offset()),
        plain: block.parameters().is_none_or(|p| p.as_block_parameters_node().is_some()),
        body: block.body(),
        method,
        unparenthesized_args,
    })
}
