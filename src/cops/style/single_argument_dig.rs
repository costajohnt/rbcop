use crate::helpers::node_types::range;
use crate::helpers::removed_tokens::comment_or_heredoc;
use crate::prelude::*;
use ruby_prism::CallNode;

pub const NAME: &str = "Style/SingleArgumentDig";
pub static COP: SingleArgumentDig = SingleArgumentDig;
pub struct SingleArgumentDig;

/// DigHelp `dig?`: `(call _ :dig !{hash block_pass}+)` (a call with an attached block is a parser
/// `block`, not a `call`).
fn is_dig(node: &Node) -> bool {
    let Some(call) = node.as_call_node() else { return false };
    if method_name(&call) != "dig" || call.block().is_some_and(|b| b.as_block_node().is_some()) {
        return false;
    }
    let args = send_args(&call);
    !args.is_empty()
        && args.iter().all(|a| {
            !matches!(kind::of(a), kind::HASH_NODE | kind::KEYWORD_HASH_NODE | kind::BLOCK_ARGUMENT_NODE)
        })
}

fn is_dig_call(call: &CallNode) -> bool {
    is_dig(&call.as_node())
}

impl Cop for SingleArgumentDig {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE]
    }

    fn restrict_on_send(&self) -> &'static [&'static str] {
        &["dig"]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let call = node.as_call_node().unwrap();
        if method_name(&call) != "dig" || is_csend(&call) {
            return;
        }
        let Some(receiver) = call.receiver() else { return };
        let args = send_args(&call);
        let [arg] = args.as_slice() else { return };
        if matches!(
            kind::of(arg),
            kind::SPLAT_NODE
                | kind::BLOCK_ARGUMENT_NODE
                | kind::FORWARDING_ARGUMENTS_NODE
                | kind::HASH_NODE
                | kind::KEYWORD_HASH_NODE
        ) {
            return;
        }
        let parent_dig = if call.block().is_some_and(|b| b.as_block_node().is_some()) {
            false
        } else {
            helpers::parser_parent::parser_parent(cx.ancestors).is_some_and(is_dig)
        };
        if helpers::alignment::cop_enabled(cx, "Style/DigChain")
            && (receiver.as_call_node().is_some_and(|r| is_dig_call(&r)) || parent_dig)
        {
            return;
        }
        let (start, end) = send_range(&call);
        let (recv_end, (arg_start, arg_end)) = (range(&receiver).1, range(arg));
        let receiver = node_text(&receiver);
        let argument = node_text(arg);
        let original = &cx.src.text[start..end];
        let msg = format!("Use `{receiver}[{argument}]` instead of `{original}`.");
        let ignored = cx.state::<Vec<(usize, usize)>>().iter().any(|&(a, b)| a <= start && end <= b);
        let span = |l: ruby_prism::Location| (l.start_offset(), l.end_offset());
        let parens = call.opening_loc().map(span).zip(call.closing_loc().map(span));
        let opening = (recv_end, parens.map_or(arg_start, |(open, _)| open.1));
        let keep = ignored || comment_or_heredoc(cx.src, opening);
        cx.add_fix(start, end, msg, |c| {
            if keep {
                return;
            }
            c.replace(opening.0, opening.1, "[");
            match parens {
                Some((_, close)) => c.replace(close.0, close.1, "]"),
                None => c.insert_after(arg_start, arg_end, "]"),
            }
        });
        cx.state::<Vec<(usize, usize)>>().push((start, end));
    }
}
