use crate::helpers::ruby_string::{self, float_to_s};
use crate::prelude::*;

pub const NAME: &str = "Lint/LiteralInInterpolation";
pub static COP: LiteralInInterpolation = LiteralInInterpolation;
pub struct LiteralInInterpolation;

const MSG: &str = "Literal interpolation detected.";

/// Parser `str` (a single-line string literal, `?a`, a one-line heredoc, `__FILE__`).
fn parser_str(node: &Node) -> bool {
    (node.as_string_node().is_some() && !is_parser_dstr(node)) || node.as_source_file_node().is_some()
}

fn unescaped(node: &Node) -> Vec<u8> {
    node.as_string_node().map(|s| s.unescaped().to_vec()).unwrap_or_default()
}

/// rubocop-ast `basic_literal?`.
fn basic_literal(node: &Node, target_ruby: f64) -> bool {
    parser_str(node)
        || (node.as_symbol_node().is_some() && !crate::ast::is_parser_dsym(node, target_ruby))
        || matches!(
            crate::helpers::literal_node::folded_kind(node),
            kind::INTEGER_NODE
                | kind::FLOAT_NODE
                | kind::TRUE_NODE
                | kind::FALSE_NODE
                | kind::NIL_NODE
                | kind::RATIONAL_NODE
                | kind::IMAGINARY_NODE
                | kind::SOURCE_LINE_NODE
        )
}

/// `prints_as_self?`
fn prints_as_self(node: &Node, target_ruby: f64) -> bool {
    if basic_literal(node, target_ruby) {
        // Deliberate difference: an integer over MAX_INTEGER_WORDS gets no offense, since
        // `integer_to_s` is quadratic in its size (`"#{0xfff...}"` with 200k digits took 2.6 s).
        return node.as_integer_node().is_none_or(|i| i.value().to_u32_digits().1.len() <= MAX_INTEGER_WORDS);
    }
    let children: Vec<Node> = match kind::of(node) {
        kind::ARRAY_NODE => node.as_array_node().unwrap().elements().iter().collect(),
        kind::HASH_NODE => node.as_hash_node().unwrap().elements().iter().collect(),
        kind::ASSOC_NODE => {
            let a = node.as_assoc_node().unwrap();
            vec![a.key(), a.value()]
        }
        kind::RANGE_NODE => {
            let r = node.as_range_node().unwrap();
            let ends: Vec<Node> = [r.left(), r.right()].into_iter().flatten().collect();
            // numeric_open_range?
            let numeric = |n: &Node| {
                matches!(crate::helpers::literal_node::folded_kind(n), kind::INTEGER_NODE | kind::FLOAT_NODE)
            };
            if ends.len() < 2 && !ends.iter().all(numeric) {
                return false;
            }
            ends
        }
        _ => return false,
    };
    children.iter().all(|child| prints_as_self(child, target_ruby))
}

/// `string.gsub(/[\\"]|#(?=[@{$])/, '\\\\\&')`
fn escape_string_content(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' || c == '"' || (c == '#' && matches!(chars.peek(), Some('@' | '{' | '$'))) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn quote_escaped(s: &str) -> String {
    s.replace('"', "\\\"")
}

/// 32-bit words in the largest integer literal the cop converts to decimal (about 9,600 digits).
const MAX_INTEGER_WORDS: usize = 1000;

/// Integer#to_s of an IntegerNode's value.
fn integer_to_s(node: &ruby_prism::IntegerNode) -> String {
    let value = node.value();
    let (negative, words) = value.to_u32_digits();
    let mut words: Vec<u32> = words.to_vec();
    let mut chunks = Vec::new();
    while words.iter().any(|&w| w != 0) {
        let mut rem: u64 = 0;
        for w in words.iter_mut().rev() {
            let cur = (rem << 32) | u64::from(*w);
            *w = (cur / 1_000_000_000) as u32;
            rem = cur % 1_000_000_000;
        }
        chunks.push(rem as u32);
    }
    let mut out = String::from(if negative { "-" } else { "" });
    match chunks.split_last() {
        None => out.push('0'),
        Some((first, rest)) => {
            out.push_str(&first.to_string());
            for c in rest.iter().rev() {
                out.push_str(&format!("{c:09}"));
            }
        }
    }
    out
}

struct Values<'a> {
    text: &'a str,
}

impl Values<'_> {
    fn source(&self, node: &Node) -> String {
        quote_escaped(node_text(node))
    }

    /// `autocorrected_value` / `autocorrected_value_in_hash`.
    fn value(&self, node: &Node, in_hash: bool) -> String {
        // A folded `- 1` is `(int -1)`: its value, negated.
        if let Some(lit) = crate::helpers::literal_node::folded_numeric(node) {
            let neg = crate::helpers::literal_node::folded_negative(node);
            return match kind::of(&lit) {
                kind::INTEGER_NODE => {
                    let s = integer_to_s(&lit.as_integer_node().unwrap());
                    if s == "0" || !neg { s } else { format!("-{s}") }
                }
                kind::FLOAT_NODE => {
                    let v = lit.as_float_node().unwrap().value();
                    float_to_s(if neg { -v } else { v })
                }
                _ => self.source(node),
            };
        }
        match kind::of(node) {
            kind::INTEGER_NODE => integer_to_s(&node.as_integer_node().unwrap()),
            kind::FLOAT_NODE => float_to_s(node.as_float_node().unwrap().value()),
            kind::STRING_NODE if parser_str(node) => {
                let bytes = unescaped(node);
                match (in_hash, std::str::from_utf8(&bytes)) {
                    (true, _) => escape_string_content(&ruby_string::inspect(&bytes)),
                    (false, Ok(s)) => escape_string_content(s),
                    (false, Err(_)) => strip_quotes(node_text(node)).to_string(),
                }
            }
            kind::SYMBOL_NODE => {
                let sym = node.as_symbol_node().unwrap();
                if in_hash {
                    return escape_string_content(&ruby_string::symbol_inspect(sym.unescaped()));
                }
                let l = node.location();
                let start = sym.opening_loc().map_or(l.start_offset(), |o| o.end_offset());
                let end = sym.closing_loc().map_or(l.end_offset(), |c| c.start_offset());
                quote_escaped(&self.text[start..end])
            }
            kind::ARRAY_NODE => {
                let array = node.as_array_node().unwrap();
                match array.opening_loc() {
                    Some(o) if o.as_slice().starts_with(b"%") => {
                        let words: Vec<String> = array
                            .elements()
                            .iter()
                            .map(|w| match w.as_symbol_node() {
                                Some(s) => ruby_string::inspect(s.unescaped()),
                                None => ruby_string::inspect(&unescaped(&w)),
                            })
                            .collect();
                        escape_string_content(&format!("[{}]", words.join(", ")))
                    }
                    _ => escape_string_content(node_text(node)),
                }
            }
            kind::HASH_NODE => {
                let pairs: Vec<String> = node
                    .as_hash_node()
                    .unwrap()
                    .elements()
                    .iter()
                    .map(|p| {
                        let a = p.as_assoc_node().unwrap();
                        format!("{}=>{}", self.value(&a.key(), true), self.value(&a.value(), true))
                    })
                    .collect();
                format!("{{{}}}", pairs.join(", "))
            }
            kind::NIL_NODE if !in_hash => String::new(),
            _ => self.source(node),
        }
    }
}

/// `source.delete_prefix('"').delete_suffix('"')`
fn strip_quotes(s: &str) -> &str {
    let s = s.strip_prefix('"').unwrap_or(s);
    s.strip_suffix('"').unwrap_or(s)
}

/// handle_special_regexp_chars: `(\\*)/` keeps the compiled number of backslashes.
fn escape_slashes(value: &str) -> String {
    let mut out = String::new();
    let mut backslashes = 0;
    for c in value.chars() {
        match c {
            '\\' => backslashes += 1,
            '/' => {
                let needed = 2 * ((backslashes + 1) / 4) + 1;
                out.push_str(&"\\".repeat(needed));
                out.push('/');
                backslashes = 0;
            }
            _ => {
                out.push_str(&"\\".repeat(backslashes));
                backslashes = 0;
                out.push(c);
            }
        }
    }
    out.push_str(&"\\".repeat(backslashes));
    out
}

fn is_regexp(node: &Node) -> bool {
    matches!(kind::of(node), kind::INTERPOLATED_REGULAR_EXPRESSION_NODE | kind::INTERPOLATED_MATCH_LAST_LINE_NODE)
}

impl Cop for LiteralInInterpolation {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::EMBEDDED_STATEMENTS_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let Some(parent) = cx.parent() else { return };
        let Some(last) = offending(cx, node, parent) else { return };
        let Some(value) = correctable_value(cx, node, &last, parent) else { return };
        let text = node_text(&last);
        let invalid_str = parser_str(&last) && std::str::from_utf8(&unescaped(&last)).is_err();
        let replacement = if invalid_str { strip_quotes(text).to_string() } else { value };
        // Each interpolation is checked against the original source, so correcting it in the same
        // pass as a preceding one that leaves a `#` (or nothing) could join that `#` and a `{`
        // from this one. It's left for the next iteration instead.
        let b = node.location();
        let (bs, be) = (b.start_offset(), b.end_offset());
        let parts = interpolation_parts(parent);
        let follows = parts
            .iter()
            .position(|p| p.location().start_offset() == bs)
            .and_then(|i| i.checked_sub(1))
            .map(|i| &parts[i])
            .filter(|prev| prev.as_embedded_statements_node().is_some())
            .and_then(|prev| {
                let prev_last = offending(cx, prev, parent)?;
                correctable_value(cx, prev, &prev_last, parent)
            })
            .is_some_and(|v| v.is_empty() || v.ends_with('#'));
        let l = last.location();
        cx.add_fix(l.start_offset(), l.end_offset(), MSG, |c| {
            if !follows {
                c.replace(bs, be, &replacement);
            }
        });
    }
}

/// The parts of an interpolated literal (parser dstr/dsym/regexp/xstr children).
fn interpolation_parts<'pr>(parent: &Node<'pr>) -> Vec<Node<'pr>> {
    match kind::of(parent) {
        kind::INTERPOLATED_STRING_NODE => parent.as_interpolated_string_node().unwrap().parts().iter().collect(),
        kind::INTERPOLATED_SYMBOL_NODE => parent.as_interpolated_symbol_node().unwrap().parts().iter().collect(),
        kind::INTERPOLATED_REGULAR_EXPRESSION_NODE => parent.as_interpolated_regular_expression_node().unwrap().parts().iter().collect(),
        kind::INTERPOLATED_MATCH_LAST_LINE_NODE => parent.as_interpolated_match_last_line_node().unwrap().parts().iter().collect(),
        kind::INTERPOLATED_X_STRING_NODE => parent.as_interpolated_x_string_node().unwrap().parts().iter().collect(),
        _ => Vec::new(),
    }
}

/// `offending?` of the interpolation's final node: that node when it is a literal the cop reports.
fn offending<'pr>(cx: &Cx, node: &Node<'pr>, parent: &Node) -> Option<Node<'pr>> {
    let e = node.as_embedded_statements_node()?;
    let last = e.statements().and_then(|s| s.body().last())?;
    let src = cx.src;
    let text = node_text(&last);
    // special_keyword?
    let no_begin = last.as_string_node().is_some_and(|s| s.opening_loc().is_none() || is_heredoc(&last));
    if (parser_str(&last) && (no_begin || last.as_source_file_node().is_some())) || text == "__LINE__" {
        return None;
    }
    if !prints_as_self(&last, cx.config.target_ruby) {
        return None;
    }
    // Special case for Layout/TrailingWhitespace: a blank string ending a heredoc line.
    // `[[:space:]]` (1.92): Unicode spaces such as U+3000 count, NUL does not.
    let space = parser_str(&last) && std::str::from_utf8(&unescaped(&last)).is_ok_and(|s| s.chars().all(char::is_whitespace));
    if space && parent.as_interpolated_string_node().is_some() && is_heredoc(parent) {
        let be = node.location().end_offset();
        let line = src.lines[src.line_of(be) - 1];
        if line.chars().count() == src.column(be) {
            return None;
        }
    }
    if last.as_array_node().is_some() && is_regexp(parent) {
        return None;
    }
    Some(last)
}

type Delimiters<'pr> = (Option<ruby_prism::Location<'pr>>, Option<ruby_prism::Location<'pr>>);

/// `loc.begin` and `loc.end` of an interpolated literal.
fn delimiters<'pr>(parent: &Node<'pr>) -> Delimiters<'pr> {
    if let Some(n) = parent.as_interpolated_string_node() {
        (n.opening_loc(), n.closing_loc())
    } else if let Some(n) = parent.as_interpolated_symbol_node() {
        (n.opening_loc(), n.closing_loc())
    } else if let Some(n) = parent.as_interpolated_regular_expression_node() {
        (Some(n.opening_loc()), Some(n.closing_loc()))
    } else if let Some(n) = parent.as_interpolated_match_last_line_node() {
        (Some(n.opening_loc()), Some(n.closing_loc()))
    } else if let Some(n) = parent.as_interpolated_x_string_node() {
        (Some(n.opening_loc()), Some(n.closing_loc()))
    } else {
        (None, None)
    }
}

/// `breaks_delimiters?`: the value would end the enclosing literal early. A heredoc has no delimiters.
fn breaks_delimiters((begin, end): &Delimiters, regexp: bool, value: &str) -> bool {
    let (Some(begin), Some(end)) = (begin.as_ref().map(text), end.as_ref().map(text)) else { return false };
    let (Some(opening), Some(closing)) = (begin.chars().last(), end.chars().next()) else { return false };
    if begin.starts_with("<<") {
        return false;
    }
    if opening != closing {
        // balanced?
        let mut depth = 0;
        for c in value.chars() {
            depth += i32::from(c == opening) - i32::from(c == closing);
            if depth < 0 {
                return true;
            }
        }
        return depth != 0;
    }
    let escaped = closing == '"' || (closing == '/' && regexp && begin == "/");
    !escaped && value.contains(closing)
}

/// `unescaped_hash_sign?`: ends with a `#` that is not backslash-escaped.
fn unescaped_hash_sign(text: &str) -> bool {
    text.strip_suffix('#').is_some_and(|t| (t.len() - t.trim_end_matches('\\').len()) % 2 == 0)
}

/// `correctable_value`: the replacement text, or None when the interpolation must stay.
fn correctable_value(cx: &Cx, node: &Node, last: &Node, parent: &Node) -> Option<String> {
    let src = cx.src;
    let values = Values { text: src.text };
    let mut value = values.value(last, false);
    let slash_regexp = parent
        .as_interpolated_regular_expression_node()
        .is_some_and(|r| r.opening_loc().as_slice() == b"/")
        || parent.as_interpolated_match_last_line_node().is_some_and(|r| r.opening_loc().as_slice() == b"/");
    if slash_regexp && value.contains('/') {
        value = escape_slashes(&value);
    }
    let b = node.location();
    let (bs, be) = (b.start_offset(), b.end_offset());
    let next_char = src.text[be..].chars().next();
    // starts_interpolation_after_hash_sign?: removing an empty value puts the `#` right before
    // what follows the interpolation.
    let following = format!("{value}{}", next_char.map(String::from).unwrap_or_default());
    if following.starts_with(['{', '@', '$']) && unescaped_hash_sign(&src.text[..bs]) {
        return None;
    }
    // escape_trailing_hash_sign
    if next_char.is_some_and(|c| matches!(c, '{' | '@' | '$')) && unescaped_hash_sign(&value) {
        value = format!("{}\\#", value.strip_suffix('#').unwrap());
    }
    // %W and %I split the content into words before expansion treating each interpolation as a
    // word component, so interpolation should not be removed if the expanded value contains a space.
    let n = cx.ancestors.len();
    let percent_array = matches!(kind::of(parent), kind::INTERPOLATED_STRING_NODE | kind::INTERPOLATED_SYMBOL_NODE)
        .then(|| cx.ancestors[..n - 1].last().and_then(|a| a.as_array_node()))
        .flatten()
        .filter(|a| a.opening_loc().is_some_and(|o| o.as_slice().starts_with(b"%")));
    if percent_array.is_some() && (value.is_empty() || value.contains([' ', '\t', '\n', '\x0b', '\x0c', '\r'])) {
        return None;
    }
    let delimiters = match &percent_array {
        Some(a) => (a.opening_loc(), a.closing_loc()),
        None => delimiters(parent),
    };
    if breaks_delimiters(&delimiters, is_regexp(parent), &value) {
        return None;
    }
    Some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ruby_float_to_s() {
        for (f, s) in [
            (1e20, "1.0e+20"),
            (1e15, "1.0e+15"),
            (1e14, "100000000000000.0"),
            (0.0001, "0.0001"),
            (0.00001, "1.0e-05"),
            (1.5e-7, "1.5e-07"),
            (1.234567890123456e15, "1.234567890123456e+15"),
            (-0.0, "-0.0"),
            (0.0012, "0.0012"),
            (100.0, "100.0"),
            (1.5, "1.5"),
        ] {
            assert_eq!(float_to_s(f), s);
        }
    }

    #[test]
    fn slashes() {
        assert_eq!(escape_slashes("a/b"), "a\\/b");
        assert_eq!(escape_slashes("a\\\\\\/b"), "a\\\\\\/b");
    }
}
