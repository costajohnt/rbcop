//! RuboCop's EmptyLinesAroundBody mixin (Layout/EmptyLinesAround{Class,Module,Method,Block,Begin}Body
//! and Layout/EmptyLinesAroundExceptionHandlingKeywords).

use crate::cop::Cx;
use crate::node_kind as kind;
use regex::Regex;
use ruby_prism::Node;
use std::sync::LazyLock;

static COMMENT_LINE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[ \t\r\n\x0c\x0b]*#").unwrap());

/// Parser-gem children of a body: a multi-statement body (`begin`) has several, anything else one.
pub fn body_children<'pr>(body: Option<Node<'pr>>) -> Option<Vec<Node<'pr>>> {
    let body = body?;
    Some(match body.as_statements_node() {
        Some(s) => s.body().iter().collect(),
        None => vec![body],
    })
}

/// `empty_line_required?`: a def, class, module, `private`/`protected`/`public`, or one of those
/// modifiers with a modifier `if`/`unless`, returning the parser node type for the deferred message.
fn required_type(node: &Node) -> Option<&'static str> {
    match kind::of(node) {
        kind::DEF_NODE => Some(if node.as_def_node().unwrap().receiver().is_some() { "defs" } else { "def" }),
        kind::CLASS_NODE => Some("class"),
        kind::MODULE_NODE => Some("module"),
        kind::CALL_NODE => {
            let c = node.as_call_node().unwrap();
            let name = c.name().as_slice();
            // No arguments: `private :a` (and a `&blk` pass, a parser argument) is no match; with a
            // `{}`/`do` block the statement is a parser `block`.
            (c.receiver().is_none()
                && c.arguments().is_none()
                && c.block().is_none()
                && matches!(name, b"private" | b"protected" | b"public"))
            .then_some("send")
        }
        kind::IF_NODE | kind::UNLESS_NODE => {
            let modifier = crate::helpers::if_node::cond(node).is_some_and(|c| c.modifier());
            let branch = crate::helpers::if_node::if_branch(node)?;
            (modifier && required_type(&branch) == Some("send")).then_some("if")
        }
        _ => None,
    }
}

fn is_constant_definition(node: &Node) -> bool {
    matches!(kind::of(node), kind::CLASS_NODE | kind::MODULE_NODE)
}

/// `check(node, body, adjusted_first_line:)`. `range` is the node's source range, `body` its
/// parser-gem children (None for no body), `kind_name` the cop's KIND.
pub fn check(
    cx: &mut Cx,
    kind_name: &str,
    style: &str,
    range: (usize, usize),
    body: Option<&[Node]>,
    adjusted_first_line: Option<usize>,
) {
    if body.is_none() && style != "no_empty_lines" {
        return;
    }
    let src = cx.src;
    let first = src.line_of(range.0);
    let last = src.line_of(range.1.saturating_sub(1).max(range.0));
    if first == last {
        return;
    }
    let first_line = adjusted_first_line.unwrap_or(first);
    if first_line >= last {
        return;
    }
    let namespace = body.is_some_and(|b| b.len() == 1 && is_constant_definition(&b[0]));
    // parser `body.first_line` / `body.last_line`
    let body_lines = body.and_then(|b| {
        let (first, last) = (crate::ast::body_range(b.first()?), crate::ast::body_range(b.last()?));
        Some((src.line_of(first.0), src.line_of(last.1)))
    });
    match style {
        "empty_lines_except_namespace" => {
            let s = if namespace { "no_empty_lines" } else { "empty_lines" };
            check_both(cx, kind_name, s, body_lines, first_line, last);
        }
        "empty_lines_special" => {
            let Some(body) = body else { return };
            if namespace {
                check_both(cx, kind_name, "no_empty_lines", body_lines, first_line, last);
            } else {
                if body.first().is_some_and(|b| required_type(b).is_some()) {
                    check_beginning(cx, kind_name, "empty_lines", body_lines, first_line);
                } else {
                    if !deferred_at_beginning(cx, body, first_line) {
                        check_beginning(cx, kind_name, "no_empty_lines", body_lines, first_line);
                    }
                    check_deferred(cx, body);
                }
                check_ending(cx, kind_name, "empty_lines", body_lines, last);
            }
        }
        _ => check_both(cx, kind_name, style, body_lines, first_line, last),
    }
}

/// The body's first and last line.
type BodyLines = Option<(usize, usize)>;

fn check_both(cx: &mut Cx, kind_name: &str, style: &str, body: BodyLines, first_line: usize, last_line: usize) {
    let (b, e) = match style {
        "beginning_only" => ("empty_lines", "no_empty_lines"),
        "ending_only" => ("no_empty_lines", "empty_lines"),
        s => (s, s),
    };
    check_beginning(cx, kind_name, b, body, first_line);
    check_ending(cx, kind_name, e, body, last_line);
}

fn check_beginning(cx: &mut Cx, kind_name: &str, style: &str, body: BodyLines, first_line: usize) {
    let on_first_line = body.is_some_and(|(first, last)| match style {
        "no_empty_lines" => last <= first_line,
        "empty_lines" => first == first_line,
        _ => false,
    });
    if !on_first_line {
        check_source(cx, kind_name, style, first_line as i64, "beginning");
    }
}

fn check_ending(cx: &mut Cx, kind_name: &str, style: &str, body: BodyLines, last_line: usize) {
    if style == "empty_lines" && body.is_some_and(|(_, last)| last == last_line) {
        return;
    }
    check_source(cx, kind_name, style, last_line as i64 - 2, "end");
}

fn check_source(cx: &mut Cx, kind_name: &str, style: &str, line_no: i64, desc: &str) {
    match style {
        "no_empty_lines" => {
            let msg = format!("Extra empty line detected at {kind_name} body {desc}.");
            check_line(cx, style, line_no, &msg, true);
        }
        "empty_lines" => {
            let msg = format!("Empty line missing at {kind_name} body {desc}.");
            check_line(cx, style, line_no, &msg, false);
        }
        _ => {}
    }
}

/// Ruby `lines[i]` with negative indexes counting from the end.
fn line_at<'a>(lines: &[&'a str], i: i64) -> Option<&'a str> {
    let idx = if i < 0 { lines.len() as i64 + i } else { i };
    if idx < 0 {
        return None;
    }
    lines.get(idx as usize).copied()
}

/// `check_line(style, line, msg) { |l| l.empty? == want_empty }`: `line` is a 0-based index into
/// `processed_source.lines`.
pub fn check_line(cx: &mut Cx, style: &str, line: i64, msg: &str, want_empty: bool) {
    let Some(l) = line_at(&cx.src.lines, line) else { return };
    if l.is_empty() != want_empty {
        return;
    }
    let offset = if style == "empty_lines" && msg.contains("end.") { 2 } else { 1 };
    let line_no = line + offset;
    if style == "empty_lines" && leading_dot_line(cx, line_no) {
        return;
    }
    if line_no < 1 || line_no as usize > cx.src.line_count() {
        return;
    }
    let start = cx.src.line_start(line_no as usize);
    if start >= cx.src.text.len() {
        return;
    }
    let end = cx.src.char_end(start);
    if style == "empty_lines" {
        // EmptyLineCorrector (1.92.2): `replace(range.begin.adjust(begin_pos: -1), "\n\n")`, the
        // line break before the line becomes two.
        let nl = start.saturating_sub(1);
        cx.add_fix(start, end, msg, |c| c.replace(nl, start, "\n\n"));
    } else {
        cx.add_fix(start, end, msg, |c| c.remove(start, start + 1));
    }
}

/// leading_dot_line?: the first token on 1-based `line` is `.` or `&.`.
fn leading_dot_line(cx: &Cx, line: i64) -> bool {
    let src = cx.src;
    let tokens = crate::helpers::parser_tokens::sorted_tokens(src);
    let first = tokens.iter().find(|t| src.line_of(t.start) as i64 == line);
    first.is_some_and(|t| matches!(t.kind, crate::token_kind::PM_TOKEN_DOT | crate::token_kind::PM_TOKEN_AMPERSAND_DOT))
}

/// first_empty_line_required_child: its index in the body, first line and type.
fn first_required(cx: &Cx, body: &[Node]) -> Option<(usize, usize, &'static str)> {
    let (i, ty) = body.iter().enumerate().find_map(|(i, c)| required_type(c).map(|t| (i, t)))?;
    Some((i, cx.src.line_of(body[i].location().start_offset()), ty))
}

/// previous_line_ignoring_comments: a 0-based index into `processed_source.lines`.
fn previous_line_ignoring_comments(cx: &Cx, send_line: usize) -> i64 {
    let comment = |l: i64| line_at(&cx.src.lines, l).is_some_and(|s| COMMENT_LINE.is_match(s));
    (0..=send_line as i64 - 2).rev().find(|&l| !comment(l)).unwrap_or(0)
}

/// deferred_empty_line_at_beginning?: check_deferred reports the line after the opening line.
fn deferred_at_beginning(cx: &Cx, body: &[Node], first_line: usize) -> bool {
    first_required(cx, body)
        .is_some_and(|(_, l, _)| l > first_line && previous_line_ignoring_comments(cx, l) <= first_line as i64)
}

fn check_deferred(cx: &mut Cx, body: &[Node]) {
    let Some((i, node_line, ty)) = first_required(cx, body) else { return };
    let src = cx.src;
    // same_line_as_previous_statement?
    if i > 0 && src.line_of(body[i - 1].location().end_offset()) == node_line {
        return;
    }
    let line = previous_line_ignoring_comments(cx, node_line);
    if line_at(&src.lines, line).is_none_or(str::is_empty) {
        return;
    }
    let line_no = (line + 2) as usize;
    if line_no > src.line_count() {
        return;
    }
    let start = src.line_start(line_no);
    let msg = format!("Empty line missing before first {ty} definition");
    cx.add_fix(start, src.char_end(start), msg, |c| c.insert_before(start, start, "\n"));
}
