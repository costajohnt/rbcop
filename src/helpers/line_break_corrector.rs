//! RuboCop's TrailingBody mixin and LineBreakCorrector (class/module/sclass/def bodies).

use crate::prelude::*;
use crate::source::Source;

/// The parser body's first statement, or `ast::body_range` for rescue/ensure bodies.
fn first_statement(body: &Node) -> (usize, usize) {
    match body.as_statements_node().and_then(|s| s.body().iter().next()) {
        Some(first) => (first.location().start_offset(), first.location().end_offset()),
        None => body_range(body),
    }
}

/// TrailingBody#first_part_of on a Prism class/module/def `body()`: the first statement of a
/// parser `begin` (several statements, or one in parentheses), otherwise the parser body range.
pub fn first_part_of(body: &Node) -> (usize, usize) {
    let at = |n: &Node| (n.location().start_offset(), n.location().end_offset());
    let Some(statements) = body.as_statements_node() else { return body_range(body) };
    let Some(first) = statements.body().iter().next() else { return body_range(body) };
    if statements.body().len() == 1
        && let Some(inner) = first.as_parentheses_node().and_then(|p| p.body())
    {
        return match inner.as_statements_node() {
            Some(s) => s.body().iter().next().map_or_else(|| at(&first), |n| at(&n)),
            None => at(&inner),
        };
    }
    at(&first)
}

/// TrailingBody#trailing_body?: a body, a multi-line node, and the body starting on its first line.
pub fn trailing_body(src: &Source, node: &Node, body: Option<&Node>) -> bool {
    let Some(body) = body else { return false };
    let l = node.location();
    let first = src.line_of(l.start_offset());
    first != src.line_of(l.end_offset()) && first == src.line_of(first_statement(body).0)
}

/// LineBreakCorrector.break_line_before: newline plus `keyword column + steps * width` spaces.
pub fn break_line_before(c: &mut Corrector, range: (usize, usize), keyword_col: usize, width: i64, steps: i64) {
    let pad = (keyword_col as i64 + steps * width).max(0) as usize;
    c.insert_before(range.0, range.1, &format!("\n{}", " ".repeat(pad)));
}

/// LineBreakCorrector.move_comment: the comment on the node's first line goes above the node.
pub fn move_comment(c: &mut Corrector, src: &Source, node: (usize, usize), keyword_col: usize) {
    let Some(cm) = src.comment_on_line(src.line_of(node.0)) else { return };
    let text = &src.text[cm.start..cm.end];
    c.insert_before(node.0, node.1, &format!("{text}\n{}", " ".repeat(keyword_col)));
    c.remove(cm.start, cm.end);
}

/// LineBreakCorrector.correct_trailing_body for a class/module/sclass/def `node` whose keyword
/// starts at `keyword` and whose Prism body is `body`.
///
/// Deliberate difference: a body in parentheses moves whole. RuboCop breaks the line inside them
/// (`first_part_of`), again in every pass (`class A; (a)`), or into invalid code (`def a; (b; c)`).
pub fn correct_trailing_body(c: &mut Corrector, src: &Source, node: &Node, keyword: usize, body: &Node, width: i64) {
    let l = node.location();
    let range = (l.start_offset(), l.end_offset());
    let col = src.column(keyword);
    let first = first_statement(body);
    break_line_before(c, first, col, width, 1);
    move_comment(c, src, range, col);
    // remove_semicolon: a `;` after the node start, on the body's line, left of the body.
    let (body_line, body_col) = (src.line_of(first.0), src.column(first.0));
    let semi = src.tokens().iter().find(|t| {
        t.kind == crate::token_kind::PM_TOKEN_SEMICOLON
            && t.end > range.0
            && src.line_of(t.start) == body_line
            && src.column(t.start) < body_col
    });
    if let Some(t) = semi {
        c.remove(t.start, t.end);
    }
}
