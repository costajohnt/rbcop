use crate::prelude::*;
use ruby_prism::{BlockNode, LambdaNode, Location, Visit};

pub const NAME: &str = "Layout/BlockEndNewline";
pub static COP: BlockEndNewline = BlockEndNewline;
pub struct BlockEndNewline;

/// `last_heredoc_argument(node.body)`: the terminator range (`loc.heredoc_end`, without the
/// newline) of the last single-line `str` heredoc argument of a send, searching receivers too.
fn last_heredoc_end(body: Option<&Node>) -> Option<(usize, usize)> {
    let mut node = match body.and_then(|b| b.as_statements_node()) {
        Some(s) if s.body().len() == 1 => s.body().iter().next(),
        _ => None,
    };
    while let Some(call) = node.as_ref().and_then(|n| n.as_call_node()) {
        // A call with a literal block is a parser `block`, not `send`.
        if call.block().is_some_and(|b| b.as_block_node().is_some()) {
            return None;
        }
        let heredoc = send_args(&call).into_iter().rev().find(|a| is_heredoc(a) && a.as_string_node().is_some() && !is_parser_dstr(a));
        if let Some(h) = heredoc {
            let close = h.as_string_node().unwrap().closing_loc().unwrap();
            let end = close.end_offset() - usize::from(close.as_slice().ends_with(b"\n"));
            return Some((close.start_offset(), end));
        }
        node = call.receiver();
    }
    None
}

/// heredoc_argument_after_block_end
fn heredoc_after(body: Option<&Node>, end: usize) -> Option<(usize, usize)> {
    last_heredoc_end(body).filter(|h| h.0 > end)
}

/// overlaps_inner_heredoc_correction?: another block under `owner` (this block's call or the
/// lambda) closes on the line of `end` and is itself corrected around a heredoc.
fn overlaps_inner_heredoc_correction(src: &crate::source::Source, owner: &Node, end: usize) -> bool {
    struct Find<'a> {
        src: &'a crate::source::Source<'a>,
        end: usize,
        found: bool,
    }
    impl Find<'_> {
        fn check(&mut self, body: Option<Node>, opening: Location, closing: Location) {
            let (src, at) = (self.src, closing.start_offset());
            self.found |= at != self.end
                && src.line_of(at) == src.line_of(self.end)
                && src.line_of(opening.start_offset()) != src.line_of(at)
                && !helpers::alignment::begins_its_line(src, at)
                && heredoc_after(body.as_ref(), at).is_some();
        }
    }
    impl<'pr> Visit<'pr> for Find<'_> {
        fn visit_block_node(&mut self, b: &BlockNode<'pr>) {
            self.check(b.body(), b.opening_loc(), b.closing_loc());
            ruby_prism::visit_block_node(self, b);
        }
        fn visit_lambda_node(&mut self, l: &LambdaNode<'pr>) {
            self.check(l.body(), l.opening_loc(), l.closing_loc());
            ruby_prism::visit_lambda_node(self, l);
        }
    }
    let mut f = Find { src, end, found: false };
    f.visit(owner);
    f.found
}

/// code_end_pos: the end of the code on the line of `end`, before any comment.
fn code_end(src: &crate::source::Source, start: usize, end: usize) -> usize {
    let line = src.line_of(end);
    match src.comment_on_line(line) {
        Some(c) => start + helpers::ruby_string::rstrip(src.slice(start, c.start)).len(),
        None => src.line_start(line) + src.lines[line - 1].len(),
    }
}

impl Cop for BlockEndNewline {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::BLOCK_NODE, kind::LAMBDA_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let (body, params, opening, closing) = if let Some(b) = node.as_block_node() {
            (b.body(), b.parameters(), b.opening_loc(), b.closing_loc())
        } else {
            let l = node.as_lambda_node().unwrap();
            (l.body(), l.parameters(), l.opening_loc(), l.closing_loc())
        };
        let src = cx.src;
        // BlockNode#single_line?: `{`/`do` and `}`/`end` on one line.
        let start = opening.start_offset();
        let end = closing.start_offset();
        if src.line_of(start) == src.line_of(end) || helpers::alignment::begins_its_line(src, end) {
            return;
        }
        let last_end = match (&body, &params) {
            (Some(b), _) => crate::ast::body_range(b).1,
            // numbered/it parameters have no source in parser; RuboCop needs a body there.
            (None, Some(p)) if p.as_block_parameters_node().is_some() => p.location().end_offset(),
            _ => return, // RuboCop crashes (args without a source range)
        };
        if src.slice(last_end, end).trim_start().starts_with(';') {
            return;
        }
        let line = src.line_of(end);
        let column = src.column(end) + 1;
        let close_end = closing.end_offset();
        let heredoc = heredoc_after(body.as_ref(), end);
        let owner = if kind::of(node) == kind::BLOCK_NODE { cx.parent() } else { None }.unwrap_or(node);
        let overlaps = overlaps_inner_heredoc_correction(src, owner, end);
        let msg = format!("Expression at {line}, {column} should be on its own line.");
        cx.add_fix(end, close_end, msg, |c| match heredoc {
            _ if overlaps => {}
            Some((hs, he)) => {
                let code_end = code_end(src, last_end, close_end);
                c.remove(last_end, code_end);
                c.insert_after(hs, he, &format!("\n{}", helpers::ruby_string::strip(src.slice(last_end, code_end))));
            }
            None => c.replace(last_end, close_end, &format!("\n{}", src.slice(last_end, close_end).trim_start())),
        });
    }
}
