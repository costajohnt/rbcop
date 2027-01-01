use crate::helpers::parser_block::{Block, block_of};
use crate::prelude::*;

pub const NAME: &str = "Standard/BlockSingleLineBraces";
pub static COP: BlockSingleLineBraces = BlockSingleLineBraces;
pub struct BlockSingleLineBraces;

const MSG: &str = "Prefer `{...}` over `do...end` for single-line blocks.";

/// The blocks passed to `ignore_node`. `ignored_node?` asks for the same node, not for a node
/// inside one, so a range is compared whole.
#[derive(Default)]
struct Ignored(Vec<(usize, usize)>);

impl Cop for BlockSingleLineBraces {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE, kind::SUPER_NODE, kind::FORWARDING_SUPER_NODE, kind::LAMBDA_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        // Parser visits the block before its send. The cop has no on_numblock or on_itblock.
        if let Some(block) = block_of(node).filter(|b| b.plain) {
            on_block(cx, &block);
        }
        // on_send only: the cop has no on_csend.
        if let Some(call) = node.as_call_node().filter(|c| !c.is_safe_navigation()) {
            on_send(cx, &call);
        }
    }
}

fn on_send(cx: &mut Cx, call: &ruby_prism::CallNode) {
    let args = send_args(call);
    if args.is_empty() || call.opening_loc().is_some_and(|o| o.as_slice() == b"(") {
        return;
    }
    let name = method_name(call);
    let assignment = name.ends_with('=') && !matches!(name, "==" | "!=" | "===" | "<=" | ">=");
    if helpers::node_types::is_operator_method(name) || assignment {
        return;
    }
    // Without parentheses around the arguments, braces and do-end bind differently.
    let mut found = Vec::new();
    for arg in &args {
        get_blocks(arg, &mut found);
    }
    cx.state::<Ignored>().0.extend(found);
}

/// `get_blocks`: a `block`, the receiver chain of a `send`, and the pairs of a hash without braces.
/// Nothing else: not a numblock, a csend, or a send's arguments.
fn get_blocks(node: &Node, out: &mut Vec<(usize, usize)>) {
    if let Some(b) = block_of(node) {
        if b.plain {
            out.push(b.range);
        }
    } else if let Some(c) = node.as_call_node() {
        if let Some(r) = c.receiver().filter(|_| !c.is_safe_navigation()) {
            get_blocks(&r, out);
        }
    } else if let Some(h) = node.as_keyword_hash_node() {
        for e in h.elements().iter() {
            get_blocks(&e, out);
        }
    } else if let Some(p) = node.as_assoc_node() {
        get_blocks(&p.key(), out);
        get_blocks(&p.value(), out);
    }
}

fn on_block(cx: &mut Cx, b: &Block) {
    if cx.state::<Ignored>().0.contains(&b.range) {
        return;
    }
    let src = cx.src;
    // proper_block_style?: multiline, or braces.
    if src.line_of(b.opening.0) != src.line_of(b.closing.0) || src.slice(b.closing.0, b.closing.1) == "}" {
        return;
    }
    // correction_would_break_code?
    let breaks = b.unparenthesized_args;
    let (open, close) = (b.opening, b.closing);
    let space_after =
        src.text.as_bytes().get(open.0 + 2).is_some_and(|&c| helpers::parser_tokens::is_ruby_space(c));
    cx.add_fix(open.0, open.1, MSG, |c| {
        if breaks {
            return;
        }
        if !space_after {
            c.insert_after(open.0, open.1, " ");
        }
        c.replace(open.0, open.1, "{");
        c.replace(close.0, close.1, "}");
    });
}
