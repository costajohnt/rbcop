//! Capture groups of a regexp literal, as RuboCop's `RegexpNode#each_capture` finds them through
//! regexp_parser on the literal's source (interpolations blanked).

use crate::prelude::*;

/// (named, numbered) capture group counts of a Prism regexp literal; None when parser would call
/// it `interpolation?` (a `#{}` part; `#@ivar` parts stay in the source as written).
/// A regexp with the `s` or `e` option (#815) or a raw NUL (#922) has no `parsed_tree`, so no
/// captures.
pub fn regexp_captures(node: &Node) -> Option<(usize, usize)> {
    use crate::helpers::regexp_parser::encoding_option;
    if let Some(r) = node.as_regular_expression_node() {
        if encoding_option(r.closing_loc().as_slice()) {
            return Some((0, 0));
        }
        return Some(tree_captures(text(&r.content_loc()).as_bytes(), r.is_extended()));
    }
    let r = node.as_interpolated_regular_expression_node()?;
    if r.parts().iter().any(|p| p.as_embedded_statements_node().is_some()) {
        return None;
    }
    if encoding_option(r.closing_loc().as_slice()) {
        return Some((0, 0));
    }
    let (open, close) = (r.opening_loc().end_offset(), r.closing_loc().start_offset());
    let src = r.location();
    let base = src.start_offset();
    let all = src.as_slice();
    Some(tree_captures(&all[open - base..close - base], r.is_extended()))
}

fn tree_captures(s: &[u8], extended: bool) -> (usize, usize) {
    match scan(s, extended) {
        (_, _, true) => (0, 0),
        (named, numbered, false) => (named.len(), numbered),
    }
}

/// Count `(...)` capture groups in regexp source: plain groups are numbered, `(?<n>` / `(?'n'`
/// named; escapes, character classes, `(?#...)` and (with /x) `#` comments are skipped.
pub fn count_captures(s: &[u8], extended: bool) -> (usize, usize) {
    let (named, numbered, _) = scan(s, extended);
    (named.len(), numbered)
}

/// `regexp.to_regexp.named_captures.keys` of a non-interpolated regexp literal: every group name,
/// first occurrence order, whether or not it is a valid local variable name (`(?<OS>..)`).
pub fn capture_names(node: &Node) -> Vec<String> {
    let Some(r) = node.as_regular_expression_node() else { return Vec::new() };
    let mut names: Vec<String> = Vec::new();
    for name in scan(r.content_loc().as_slice(), r.is_extended()).0 {
        let name = String::from_utf8_lossy(name).into_owned();
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// (named group names, numbered group count, whether regexp_parser raises on a raw NUL: one outside
/// escapes, classes and comments, as in `regexp_parser::parse`). Ruby's own regexps accept it.
fn scan(s: &[u8], extended: bool) -> (Vec<&[u8]>, usize, bool) {
    let (mut named, mut numbered, mut nul) = (Vec::new(), 0, false);
    let mut i = 0;
    while i < s.len() {
        match s[i] {
            b'\\' => i += 2,
            b'[' => i = skip_class(s, i),
            b'#' if extended => {
                while i < s.len() && s[i] != b'\n' {
                    i += 1;
                }
            }
            b'(' => {
                if s.get(i + 1) != Some(&b'?') {
                    numbered += 1;
                } else {
                    match (s.get(i + 2), s.get(i + 3)) {
                        (Some(b'<'), Some(c)) if *c != b'=' && *c != b'!' => named.push(group_name(s, i + 3, b'>')),
                        (Some(b'\''), _) => named.push(group_name(s, i + 3, b'\'')),
                        (Some(b'#'), _) => {
                            while i < s.len() && s[i] != b')' {
                                i += 1;
                            }
                        }
                        // `(?(<a>)b|c)`, `(?(1)b|c)`: the condition is no group.
                        (Some(b'('), _) => i += s[i..].iter().position(|&b| b == b')').unwrap_or(0),
                        _ => {}
                    }
                }
                i += 1;
            }
            c => {
                nul |= c == 0;
                i += 1;
            }
        }
    }
    (named, numbered, nul)
}

/// The group name starting at `s[from]`, up to `close`.
fn group_name(s: &[u8], from: usize, close: u8) -> &[u8] {
    let rest = &s[from.min(s.len())..];
    &rest[..rest.iter().position(|&b| b == close).unwrap_or(rest.len())]
}

/// Index just past the character class starting at `s[i] == '['` (nested classes included).
fn skip_class(s: &[u8], mut i: usize) -> usize {
    let mut depth = 0;
    while i < s.len() {
        match s[i] {
            b'\\' => i += 1,
            b'[' => depth += 1,
            b']' => {
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    i
}

#[cfg(test)]
mod tests {
    use super::{count_captures, tree_captures};

    #[test]
    fn captures() {
        assert_eq!(count_captures(br"(?<a>x)(y)\((?:z)[(]", false), (1, 1));
        assert_eq!(count_captures(b"(?'a'x)(?<=y)(?<!z)(?#(c)(d)", false), (1, 1));
        assert_eq!(count_captures(b"a # (x)\n(y)", true), (0, 1));
        assert_eq!(count_captures(b"[[:alpha:](]()", false), (0, 1));
        assert_eq!(count_captures(b"(?<a>x)\0", false), (1, 0));
        assert_eq!(tree_captures(b"(?<a>x)\0", false), (0, 0));
        assert_eq!(tree_captures(b"(x)[\0]\\\0(?#\0)", false), (0, 1));
    }
}
