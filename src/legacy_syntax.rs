//! Lint/Syntax for targets below Ruby 3.3, where RuboCop parses with the parser gem's grammar for the
//! target (Parser::Ruby20 ... Ruby32) instead of Prism. rbcop parses with Prism's 3.3 grammar, which
//! accepts newer syntax, so this finds the constructs the target's grammar rejects (one AST walk)
//! and reproduces the parser gem's diagnostics: `unexpected token <tok>` at the token where its LALR
//! parser fails, plus whichever later errors racc's error recovery lets through.
//!
//! Files Prism rejects too get the same treatment, seeded with Prism's first syntax error.
//!
//! Recovery model (racc + the grammar's `stmts: error stmt` / `top_stmts: error top_stmt`), checked
//! against the parser gem on probe files: on an error the parser pops to the innermost construct
//! whose statement body has begun, discards tokens until one that can start a statement, and parses
//! on from there as a new statement; a further error is reported only after three tokens have been
//! shifted since the last one. Constructs popped this way leave their closers unmatched
//! (`unexpected token kEND`, `$end`), and a popped def leaves the parser's in_def flag set (`class
//! definition in method body`, `dynamic constant assignment`). Where the resumed parse fails next
//! comes from re-parsing the rest of the file with Prism behind the open constructs' headers; where
//! that parse reads other tokens than the whole-file one, the simulation goes on over its tokens.
//! ponytail: an approximation of the LALR automaton, not a port of its tables; the remaining
//! differences are listed in docs/known-gaps.md.

use regex::Regex;
use ruby_prism::{Node, Token, Visit};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

/// (start, end, message) of each parser-gem diagnostic, before Lint/Syntax's location adjustment.
/// `seed`: where the source fails to parse even with Prism (see `failure_offset`); `actions`: end
/// offsets of the semantic errors (reported by the caller), whose yyerror also starts recovery;
/// `circular`: the reads of circular argument references, reported here unless recovery skips them.
/// Also the offset from which `prism_tokens` are not what the parser gem's lexer reads.
pub fn diagnostics(
    root: &Node,
    prism_tokens: &[Token],
    text: &str,
    target: f64,
    seed: Option<usize>,
    actions: &[usize],
    circular: &[(usize, usize)],
) -> (Vec<(usize, usize, String)>, usize) {
    let toks = convert(prism_tokens, text, target);
    let sorted = by_start(&toks);
    let mut w = Walk { target, text, toks: &sorted, ..Walk::default() };
    w.visit(root);
    // Before 2.7 a comment line ends the statement before a leading `.`/`&.` (`convert`), which
    // then cannot start one; Prism accepts the call, so there is no seed for it.
    if target < 2.7 {
        for p in sorted.windows(2).filter(|p| p[0].name == "tNL" && matches!(p[1].name, "tDOT" | "tAMPER")) {
            w.violations.entry(p[1].start).or_insert(p[1].start);
        }
    }
    // An embedded document the parser gem lexes as code: its `=` is a tEQL nothing takes (#534).
    for (_, o) in embdoc_eqls(prism_tokens, text) {
        w.violations.entry(o).or_insert(o);
    }
    // A word split at a raw NUL, ^D or ^Z (`convert`): the grammar has no rule for two contents in
    // a row.
    for p in sorted.windows(2) {
        if p[0].name == "tSTRING_CONTENT"
            && p[1].name == "tSTRING_CONTENT"
            && text[..p[1].start].ends_with(['\0', '\x04', '\x1a'])
        {
            w.violations.entry(p[1].start).or_insert(p[1].start);
        }
    }
    if w.violations.is_empty() && seed.is_none() && circular.is_empty() && w.semantic.is_empty() && !w.dynamic_const {
        return (Vec::new(), usize::MAX);
    }
    // The walk's builder errors, reported as they reduce: before the first grammar failure.
    let cut = w.violations.keys().copied().chain(seed).min().unwrap_or(usize::MAX);
    let semantic: Vec<_> = std::mem::take(&mut w.semantic).into_iter().filter(|s| s.0 < cut).collect();
    let mut actions = actions.to_vec();
    actions.extend(semantic.iter().map(|s| s.1));
    actions.sort_unstable();
    let (mut out, relexed) = simulate(toks, &w, text, target, seed.unwrap_or(usize::MAX), &actions, circular);
    out.extend(semantic);
    (out, relexed)
}

/// `text` with the whitespace-only lines between a receiver and a leading `.`/`&.` (of the
/// `.`/`&.` tokens at `dots`) turned into comment lines, which Prism continues the call over, and
/// the offsets of those `#`s. The parser gem (2.7 to 3.2) skips such lines, but an empty line ends
/// the statement there too, so a dot after one keeps its error. Parse the copy with
/// `parse_with_version_and_tokens_restoring` so no slice of the AST reads a `#` (#169).
pub fn continue_over_blank_lines(text: &str, dots: &[usize]) -> Option<(Vec<u8>, Vec<usize>)> {
    // The gem's `c_space`.
    const SPACE: [char; 5] = [' ', '\t', '\r', '\x0c', '\x0b'];
    let mut fake = Vec::new();
    for &dot in dots {
        if !text[dot..].starts_with('.') && !text[dot..].starts_with("&.") {
            continue;
        }
        // Walk back over the indentation only: an rfind per dot is quadratic on one long line (#316).
        let mut line_start = text[..dot].trim_end_matches(SPACE).len();
        if line_start > 0 && text.as_bytes()[line_start - 1] != b'\n' {
            continue;
        }
        let mut blank = Vec::new();
        while line_start > 0 {
            let prev = text[..line_start - 1].rfind('\n').map_or(0, |i| i + 1);
            let line = &text[prev..line_start - 1];
            if line.is_empty() {
                blank.clear();
                break;
            }
            let rest = line.trim_start_matches(SPACE);
            if rest.is_empty() {
                blank.push(prev);
            } else if !rest.starts_with('#') {
                break;
            }
            line_start = prev;
        }
        fake.extend(blank);
    }
    if fake.is_empty() {
        return None;
    }
    let mut bytes = text.as_bytes().to_vec();
    for &f in &fake {
        bytes[f] = b'#';
    }
    Some((bytes, fake))
}

/// Where the parser gem ends a plain heredoc, and how a copy makes Prism end it there too.
pub struct PlainHeredoc {
    /// The end of the terminator line (where the next heredoc on the opener's line starts).
    pub after: usize,
    /// Byte edits of the copy (none when Prism ends the heredoc there already).
    pub edits: Vec<(usize, u8)>,
    /// `(delimiter, line start)`: where Prism's terminator is in the copy and where the parser
    /// gem's starts (`ParseResult::move_heredoc_ends`).
    pub moved: Option<(usize, usize)>,
}

/// For the plain heredoc (`<<ID`, `<<'ID'`, `<<"ID"`, ``<<`ID` ``, also the empty `<<''`) that
/// `tokens[i]` opens, whose body starts at `body` (default: the next token): the parser gem
/// (Literal#delimiter?) closes it at the first line that is the delimiter after spaces and tabs
/// (trailing `\r`s dropped), Prism only at a line that is exactly the delimiter (#318, #355). When
/// the parser gem's terminator comes first, the copy moves the previous line's newline after the
/// terminator's indentation (`foo\n  EOS` -> `foo  \nEOS`), so the next line keeps its column (an
/// `=begin`, another heredoc's body or terminator; #353). When the previous line is another
/// heredoc's terminator (or the file ends without a newline after a `<<''` terminator), the
/// indentation moves to the start of the next line instead (`  EOS\n` -> `EOS\n  `). None for
/// other heredocs and when no line closes it.
// ponytail: a `#{...}` spanning lines is not skipped; its lines are taken as body lines.
pub fn plain_heredoc_terminator(text: &str, tokens: &[Token], i: usize, body: Option<usize>) -> Option<PlainHeredoc> {
    let t = &tokens[i];
    let rest = text.get(t.start..t.end)?.strip_prefix("<<")?;
    let (id, interpolating) = match rest.as_bytes().first() {
        Some(b'-' | b'~') => return None,
        Some(&q @ (b'\'' | b'"' | b'`')) => (rest.get(1..rest.len() - 1)?, q != b'\''),
        _ => (rest, true),
    };
    let body = body.or_else(|| tokens.get(i + 1).map(|n| n.start))?;
    if body <= t.end || !text[..body].ends_with('\n') {
        return None;
    }
    let bytes = text.as_bytes();
    let (mut start, mut continued) = (body, false);
    while start < text.len() {
        let end = text[start..].find('\n').map_or(text.len(), |n| start + n + 1);
        let line = text[start..end].strip_suffix('\n').unwrap_or(&text[start..end]);
        if line.strip_suffix('\r').unwrap_or(line) == id {
            return Some(PlainHeredoc { after: end, edits: Vec::new(), moved: None });
        }
        let line = line.trim_end_matches('\r');
        let indent = line.len().saturating_sub(id.len());
        if !continued
            && indent > 0
            && line.ends_with(id)
            && line.as_bytes()[..indent].iter().all(|&b| matches!(b, b' ' | b'\t'))
        {
            let delim = start + indent;
            // The previous line is this body's or the opener's (ending in neither `\r` nor a `\`
            // continuation): its newline moves to just before the delimiter.
            let opener_line = !text[t.end..start - 1].contains('\n');
            // Prism finds no empty terminator line at the end of the file without a newline.
            let nl = text[start..end].ends_with('\n');
            if (start > body || opener_line) && !matches!(bytes[start - 2], b'\r' | b'\\') && (nl || !id.is_empty()) {
                let mut edits: Vec<(usize, u8)> = (start..delim).map(|o| (o - 1, bytes[o])).collect();
                edits.push((delim - 1, b'\n'));
                return Some(PlainHeredoc { after: end, edits, moved: Some((delim, start)) });
            }
            if line.len() + usize::from(nl) != end - start {
                return None;
            }
            // Without a final newline the new one takes a blank's place.
            let blanks = &bytes[start + usize::from(!nl)..delim];
            let moved = id.bytes().chain(*b"\n").chain(blanks.iter().copied());
            return Some(PlainHeredoc { after: end, edits: (start..).zip(moved).collect(), moved: None });
        }
        let backslashes = line.bytes().rev().take_while(|&b| b == b'\\').count();
        continued = interpolating && backslashes % 2 == 1;
        start = end;
    }
    None
}

/// The first character of a Prism CONSTANT starting at `name` that the parser gem's lexer reads
/// as an identifier (it starts constants only at ASCII `A`-`Z`).
pub fn non_ascii_constant_start(name: &str) -> Option<char> {
    name.chars().next().filter(|c| !c.is_ascii())
}

/// A lowercase character of `c`'s UTF-8 length that is not among the file's characters (`present`)
/// and is no other capital's stand-in (`taken`): Prism reads it as an identifier start at `c`'s
/// offsets, and the name it starts can equal no other name in the file (`Ж` and `ж` stay two locals).
pub fn stand_in(c: char, present: &std::collections::HashSet<char>, taken: &[(char, Option<char>)]) -> Option<char> {
    let range = match c.len_utf8() {
        2 => 0x80..0x800,
        3 => 0x800..0x1_0000,
        _ => 0x1_0000..0x11_0000,
    };
    range
        .filter_map(char::from_u32)
        .find(|&l| l.is_lowercase() && !taken.iter().any(|&(_, s)| s == Some(l)) && !present.contains(&l))
}

/// The parser gem's lexer ends the input at `__END__` alone on a line it reads in its line_begin
/// state, after leading whitespace too, and before a NUL, ^D or ^Z (lexer.rl's `'__END__' ( c_eol -
/// zlen )`); Prism (and Ruby) only at column 0 before a newline or the end, so for another one
/// returns its line start and indentation length (#228, #505). Parse a copy with that line
/// rewritten to `__END__\n` + the indentation (same length), which Prism takes as the data marker.
pub fn indented_data_marker(text: &str, tokens: &[Token]) -> Option<(usize, usize)> {
    tokens.iter().enumerate().filter(|(_, t)| t.kind == "IDENTIFIER" && &text[t.start..t.end] == "__END__").find_map(
        |(i, t)| {
            // Only the indentation is walked: an rfind per token is quadratic on one long line (#316).
            let mut line = text[..t.start].trim_end_matches([' ', '\t', '\r', '\x0b', '\x0c']).len();
            // The parser gem's buffer has no BOM: it counts as indentation of the first line (#493).
            if text[..line] == *"\u{feff}" {
                line = 0;
            }
            let indent = &text[line..t.start];
            if !(line == 0 || text.as_bytes()[line - 1] == b'\n') {
                return None;
            }
            // `text` has CRLF made LF, as the parser gem's buffer (a `\r\n` left was `\r\r\n`, no
            // newline right after the marker, #542); its input ends with a NUL.
            let after = &text.as_bytes()[t.end..];
            let eol = matches!(after, [] | [b'\n' | b'\0' | b'\x04' | b'\x1a', ..]);
            let prism = indent.is_empty() && matches!(after, [] | [b'\n', ..] | [b'\r', b'\n', ..]);
            (eol && !prism && line_begin(text, tokens, i)).then_some((line, indent.len()))
        },
    )
}

/// The parser gem's lexer starts an embedded document at `=begin` followed by anything, also after
/// leading whitespace when it reads the line in its line_begin state (and after a BOM, which its
/// buffer drops, #512), and ends one at a column-0 `=end` followed by anything; Prism only at
/// column 0 and before a space or a newline. Byte rewrites for a copy Prism reads the same way:
/// the indentation's last byte (a lone BOM: its three) ends a line, so `=begin` keeps its offset at
/// a line start, and a character after `=begin`/`=end` other than a space becomes spaces.
/// The `=begin` token takes one space after it, and an `=end` right after that ends the document on
/// its line (`=begin=end`, `=begin =end`, #534): the copy has a `#` comment there (an embedded
/// document for `runner::analyze`'s comments). `orig`: the text before any rewrite (`text` is the
/// copy so far, whose spaces after `=begin` may be this function's own).
pub fn embdoc_fixups(text: &str, orig: &str, tokens: &[Token]) -> Vec<(usize, u8)> {
    let mut out = Vec::new();
    let spaced = |at: usize, out: &mut Vec<(usize, u8)>| {
        if let Some(c) = text.get(at..).and_then(|r| r.chars().next())
            && !matches!(c, ' ' | '\t' | '\r' | '\n' | '\x0b' | '\x0c')
        {
            out.extend((at..at + c.len_utf8()).map(|o| (o, b' ')));
        }
    };
    let one_line = |begin: usize| {
        let r = &orig[begin + 6..];
        r.starts_with("=end") || (r.starts_with([' ', '\t', '\r', '\x0b', '\x0c']) && r[1..].starts_with("=end"))
    };
    for (i, t) in tokens.iter().enumerate() {
        match t.kind {
            "EMBDOC_BEGIN" if one_line(t.start) => out.push((t.start, b'#')),
            "EQUAL" if text[t.end..].starts_with("begin") && tokens.get(i + 1).is_some_and(|n| n.start == t.end) => {
                let mut line = text[..t.start].trim_end_matches([' ', '\t', '\r', '\x0b', '\x0c']).len();
                if text[..line] == *"\u{feff}" {
                    line = 0;
                }
                // At column 0 in any lexer state (lexer.rl's `e_nl '=begin'`), indented in line_begin.
                if !(line == 0 || text.as_bytes()[line - 1] == b'\n') || t.start > line && !line_begin(text, tokens, i)
                {
                    continue;
                }
                if one_line(t.start) {
                    out.push((t.start, b'#'));
                    continue;
                }
                if text[line..t.start] == *"\u{feff}" {
                    out.extend((0..).zip(*b"  \n"));
                } else if t.start > line {
                    out.push((t.start - 1, b'\n'));
                }
                spaced(t.end + 5, &mut out);
            }
            "EMBDOC_LINE" if text[t.start..].starts_with("=end") => spaced(t.start + 4, &mut out),
            _ => {}
        }
    }
    out
}

/// Prism's column-0 data marker (its `__END__` token, where it stops lexing) when the parser gem's
/// lexer is not in its line_begin state there and reads an identifier instead (#337), or where a
/// `\r` follows (`text` has CRLF made LF, as the parser gem's buffer: `__END__\r\r\n` is
/// `__END__\r\n` there, and lexer.rl wants the newline right after the marker, #542): its offset.
pub fn identifier_data_marker(text: &str, tokens: &[Token]) -> Option<usize> {
    let i = tokens.iter().position(|t| t.kind == "__END__")?;
    let start = tokens[i].start;
    let cr = text.as_bytes().get(start + 7) == Some(&b'\r');
    (cr || !line_begin(text, tokens, i)).then_some(start)
}

/// The `&` of each `&.` after a singleton method's receiver (`def self&.foo`, `def (x)&.foo`): the
/// parser gem's `defs_head` takes `&.` there like `.`, Prism rejects it (#492). Parse a copy with
/// ` .` instead.
pub fn defs_and_dots(text: &str, tokens: &[Token], target: f64) -> Vec<usize> {
    let receiver_start = |i: usize| -> Option<usize> {
        if tokens[i].kind != "PARENTHESIS_RIGHT" {
            return matches!(
                tokens[i].kind,
                "IDENTIFIER"
                    | "CONSTANT"
                    | "INSTANCE_VARIABLE"
                    | "GLOBAL_VARIABLE"
                    | "CLASS_VARIABLE"
                    | "KEYWORD_SELF"
                    | "KEYWORD_NIL"
                    | "KEYWORD_TRUE"
                    | "KEYWORD_FALSE"
                    | "KEYWORD___FILE__"
                    | "KEYWORD___LINE__"
                    | "KEYWORD___ENCODING__"
            )
            .then_some(i);
        }
        let mut depth = 0;
        (0..=i).rev().find(|&j| {
            match tokens[j].kind {
                "PARENTHESIS_RIGHT" => depth += 1,
                k if k.starts_with("PARENTHESIS_LEFT") => depth -= 1,
                _ => {}
            }
            depth == 0
        })
    };
    // Also on the next line, when the lexer joins it as for a leading `.` (#504).
    let trivia = |k: &str| matches!(k, "NEWLINE" | "NEWLINE_TERMINATOR" | "IGNORED_NEWLINE" | "COMMENT");
    (2..tokens.len())
        .filter(|&i| tokens[i].kind == "AMPERSAND_DOT")
        .filter(|&i| {
            tokens[..i].iter().rposition(|t| !trivia(t.kind)).is_some_and(|j| {
                receiver_start(j).is_some_and(|r| r > 0 && tokens[r - 1].kind == "KEYWORD_DEF")
                    && joins_leading_dot(text, tokens[j].end, tokens[i].start, target)
            })
        })
        .map(|i| tokens[i].start)
        .collect()
}

const LEX_SPACE: &[u8] = b" \t\r\x0b\x0c";

/// The `&` of each `&.` after a `.`, `&.` or `::`: a method name for the parser gem (`a&. &.b` is
/// `(a&.&).b`), where Prism reads one token. Parse a copy with another operator, `|`, there (#232).
pub fn ampersand_calls(tokens: &[Token]) -> Vec<usize> {
    let mut out = Vec::new();
    let mut after_dot = false;
    for t in tokens.iter().filter(|t| !matches!(t.kind, "COMMENT" | "IGNORED_NEWLINE")) {
        let name = after_dot && t.kind == "AMPERSAND_DOT";
        if name {
            out.push(t.start);
        }
        after_dot = !name && matches!(t.kind, "DOT" | "AMPERSAND_DOT" | "COLON_COLON");
    }
    out
}

/// Errors found: (start, end, message).
pub type Found = Vec<(usize, usize, String)>;

/// Prism's errors (kind, start, end) that `pattern_edits` and `lexer_edits` look at.
pub fn pattern_errors(result: &ruby_prism::ParseResult) -> Vec<(&'static str, usize, usize)> {
    let kind = |k: &str| match k {
        "unexpected_token_ignore" => Some("token"),
        k if k.starts_with("pattern_expression_after_") || k == "expect_in_delimiter" => Some("operand"),
        _ => None,
    };
    result
        .errors()
        .filter_map(|e| Some((kind(e.type_name())?, e.location().start_offset(), e.location().end_offset())))
        .collect()
}

/// Byte rewrites for a number after a sign and whitespace in a pattern, which only the parser gem
/// accepts (`in - 1`, #126): the copy has digits in the gap, `in -11`.
pub fn pattern_edits(text: &str, errors: &[(&str, usize, usize)]) -> Vec<(usize, u8)> {
    let b = text.as_bytes();
    let code = |from: usize| from + b[from..].iter().take_while(|c| c.is_ascii_whitespace()).count();
    let mut out = Vec::new();
    for &(_, start, end) in errors.iter().filter(|e| e.0 == "operand") {
        // Located at the operand, or (after `..`) at the end of what precedes it.
        let sign = |i: &usize| matches!(b.get(*i), Some(b'-' | b'+'));
        let Some(start) = [start, code(end)].into_iter().find(sign) else { continue };
        let digits = code(start + 1);
        if digits > start + 1 && b.get(digits).is_some_and(u8::is_ascii_digit) {
            // `0x1F`: its digits too, or the gap's would end the number at the `x`.
            let radix = b[digits] == b'0' && b.get(digits + 1).is_some_and(|c| c.is_ascii_alphanumeric());
            let to = if radix {
                digits + b[digits..].iter().take_while(|c| c.is_ascii_alphanumeric() || **c == b'_').count()
            } else {
                digits
            };
            out.extend((start + 1..to).map(|i| (i, b'1')));
        }
    }
    out
}

/// What the parser gem's lexer reports and reads on after, and the byte rewrites for a copy without it:
/// `.5` without a digit before the dot (skipped), a number it cannot read (`0x`, `1_`, `08`), a
/// variable name that starts with a digit (`@1`) and a stray backslash (skipped).
pub fn lexer_edits(text: &str, tokens: &[Token], errors: &[(&str, usize, usize)]) -> (Vec<(usize, u8)>, Found) {
    static NO_INTEGER: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\A\.[0-9]+(?:_[0-9]+)*(?:[eE][+-]?[0-9]+(?:_[0-9]+)*)?").unwrap());
    static NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\A@@?[0-9]\w*").unwrap());
    let b = text.as_bytes();
    let (mut edits, mut found) = (Vec::new(), Vec::new());
    let blank = |edits: &mut Vec<(usize, u8)>, from: usize, to: usize| edits.extend((from..to).map(|i| (i, b' ')));
    for t in tokens {
        // Prism can split a character between two tokens (#250).
        let Some(rest) = text.get(t.start..) else { continue };
        if t.kind == "DOT" {
            if let Some(m) = NO_INTEGER.find(rest) {
                let end = t.start + m.end();
                found.push((t.start, end, "no .<digit> floating literal anymore; put 0 before dot".to_string()));
                blank(&mut edits, t.start, end);
            }
        } else if t.kind.starts_with("INTEGER") {
            let start = t.start + usize::from(rest.starts_with(['-', '+']));
            if let Some((end, error)) = bad_number(b, start) {
                found.push(error);
                edits.push((start, b'1'));
                blank(&mut edits, start + 1, end);
            }
        } else if rest.starts_with('@')
            && let Some(m) = NAME.find(rest)
        {
            let kind = if rest.starts_with("@@") { "a class" } else { "an instance" };
            let end = t.start + m.end();
            found.push((t.start, end, format!("`{}' is not allowed as {kind} variable name", m.as_str())));
            edits.push((t.start + m.as_str().rfind('@').unwrap_or(0) + 1, b'x'));
        }
    }
    for &(_, at, _) in errors.iter().filter(|e| e.0 == "token" && b.get(e.1) == Some(&b'\\')) {
        found.push((at, at + 1, "bare backslash only allowed before newline".to_string()));
        blank(&mut edits, at, at + 1);
    }
    (edits, found)
}

/// Heredoc terminators Prism finds after a vertical tab, form feed or CR (`<<~A` closed by `\fA`): the
/// parser gem takes only spaces and tabs before one. The copy has a letter there, so the body goes on.
pub fn heredoc_end_indents(text: &str, tokens: &[Token]) -> Vec<(usize, u8)> {
    let mut edits = Vec::new();
    for t in tokens.iter().filter(|t| t.kind == "HEREDOC_END") {
        let line = text[..t.start].rfind('\n').map_or(0, |n| n + 1);
        let indent =
            text.as_bytes()[line..t.end].iter().take_while(|b| matches!(b, b' ' | b'\t' | 0x0b | 0x0c | b'\r'));
        if let Some(i) = indent.enumerate().find(|(_, b)| !matches!(b, b' ' | b'\t')).map(|(i, _)| line + i) {
            edits.push((i, b'x'));
        }
    }
    edits
}

/// Backslashes before CR CR LF (`\r\n` here: `text` has CRLF made LF), where Prism continues the line and
/// the parser gem's lexer reports a stray backslash. It then ends the line even where an operand must
/// follow (`1 + \`): the copy has a `;` for that newline, which `convert` names tNL. As `lexer_edits`.
pub fn backslash_before_cr(text: &str, tokens: &[Token]) -> (Vec<(usize, u8)>, Found) {
    let (mut edits, mut found) = (Vec::new(), Vec::new());
    for (at, _) in text.match_indices("\\\r\n") {
        // In a string, comment or heredoc body it belongs to a token.
        if tokens.iter().any(|t| t.start <= at && at < t.end) {
            continue;
        }
        found.push((at, at + 1, "bare backslash only allowed before newline".to_string()));
        edits.push((at, b' '));
        if tokens.iter().rfind(|t| t.end <= at).is_some_and(|t| t.state & NEWLINE_IGNORED != 0) {
            edits.push((at + 2, b';'));
        }
    }
    (edits, found)
}

/// The integer at `start` when lexer.rl reports it: where it ends, and the error.
fn bad_number(b: &[u8], start: usize) -> Option<(usize, (usize, usize, String))> {
    let at = |i: usize| b.get(i).copied().unwrap_or(0);
    let (digit, digits): (fn(&u8) -> bool, usize) = match (at(start), at(start + 1)) {
        (b'0', b'x' | b'X') => (u8::is_ascii_hexdigit, start + 2),
        (b'0', b'b' | b'B') => (|c| matches!(c, b'0' | b'1'), start + 2),
        (b'0', b'o' | b'O' | b'd' | b'D') => (u8::is_ascii_digit, start + 2),
        _ => (u8::is_ascii_digit, start),
    };
    // (digit+ '_')* digit* '_'?
    let mut end = digits;
    loop {
        let run = end + b[end..].iter().take_while(|c| digit(c)).count();
        let more = run > end;
        end = run + usize::from(at(run) == b'_');
        if !more || end == run {
            break;
        }
    }
    let octal = at(start) == b'0' && !matches!(at(start + 1), b'x' | b'X' | b'b' | b'B' | b'd' | b'D');
    let error = if at(end - 1) == b'_' {
        (end - 1, end, "trailing `_' in number".to_string())
    } else if end == digits {
        (start, end, "numeric literal without digits".to_string())
    } else if octal && let Some(i) = b[digits..end].iter().position(|c| matches!(c, b'8' | b'9')) {
        (digits + i, digits + i + 1, "invalid octal digit".to_string())
    } else {
        return None;
    };
    Some((end, error))
}

/// `nil = 1`, `self += 1`: for Prism's error at the operator, the offsets of the keyword, of the
/// operator and of what follows it.
pub fn keyword_target(kind: &str, start: usize, tokens: &[Token]) -> Option<(usize, usize, usize)> {
    if !kind.starts_with("expression_not_writable_") && !kind.starts_with("expect_expression_after_") {
        return None;
    }
    let i = tokens.iter().position(|t| t.start == start)?;
    if !matches!(parser_type(tokens[i].kind), Some("tEQL" | "tOP_ASGN")) {
        return None;
    }
    let keyword = tokens.get(i.checked_sub(1)?)?;
    let value = matches!(
        keyword.kind,
        "KEYWORD_SELF"
            | "KEYWORD_NIL"
            | "KEYWORD_TRUE"
            | "KEYWORD_FALSE"
            | "KEYWORD___FILE__"
            | "KEYWORD___LINE__"
            | "KEYWORD___ENCODING__"
    );
    value.then(|| (keyword.start, start, tokens.get(i + 1).map_or(start, |t| t.start)))
}

/// Whether an `else` without `rescue` that the parsed copy has blanked out (`edits`) has no
/// statement after it.
pub fn empty_lonely_else(text: &str, tokens: &[Token], edits: &[(usize, u8)]) -> bool {
    edits.iter().filter(|&&(o, _)| text.as_bytes()[o..].starts_with(b"else")).any(|&(o, _)| {
        let next = tokens.iter().filter(|t| t.start >= o + 4).find(|t| {
            !matches!(
                t.kind,
                "NEWLINE"
                    | "NEWLINE_TERMINATOR"
                    | "SEMICOLON"
                    | "COMMENT"
                    | "IGNORED_NEWLINE"
                    | "EMBDOC_BEGIN"
                    | "EMBDOC_LINE"
                    | "EMBDOC_END"
            )
        });
        next.is_some_and(|t| matches!(t.kind, "KEYWORD_END" | "KEYWORD_ENSURE"))
    })
}

/// lexer.rl after an expression: the offset in `b` past spaces, `\` newlines and a comment.
fn skip_trivia(b: &[u8], mut i: usize) -> usize {
    loop {
        match b.get(i) {
            Some(c) if LEX_SPACE.contains(c) => i += 1,
            Some(b'\\') if b.get(i + 1) == Some(&b'\n') => i += 2,
            Some(b'#') => i += b[i..].iter().position(|&c| c == b'\n').unwrap_or(b.len() - i),
            _ => return i,
        }
    }
}

/// lexer.rl's leading_dot scan from the line start `i` in `b`: the end of the lines it skips
/// (`(c_space* w_space_comment '\n')+`: spaces, a `\` newline or a comment, then the newline; not
/// an empty line), if any. Before 2.7 such lines end the expression (a tNL, and the last newline
/// is lexed again).
fn leading_dot_lines(b: &[u8], mut i: usize) -> Option<usize> {
    let start = i;
    loop {
        let j = i + b[i..].iter().take_while(|c| LEX_SPACE.contains(c)).count();
        i = match &b[j..] {
            [b'\\', b'\n', b'\n', ..] => j + 3,
            [b'#', rest @ ..] => match rest.iter().position(|&c| c == b'\n') {
                Some(n) => j + n + 2,
                None => break,
            },
            [b'\n', ..] if j > i => j + 1,
            _ => break,
        };
    }
    (i > start).then_some(i)
}

/// Where the parser gem fails after the statement of `foo (stmt ...)` (`tLPAREN_ARG stmt opt_nl
/// tRPAREN`) at a `;` or a second tNL, from lexer.rl (#496, #503): its offset. `resume`: the end of
/// a heredoc body the statement opens, where the lexer goes on after the first newline. After that
/// newline (the tNL) the parser sets expr_endarg, which skips trivia as after the statement: a
/// newline there is a second tNL.
fn paren_arg_term(text: &str, from: usize, resume: Option<usize>, target: f64) -> Option<usize> {
    let b = &text.as_bytes()[from..];
    let term = |i: usize| matches!(b.get(i), Some(b'\n' | b';')).then_some(i);
    let nl = term(skip_trivia(b, 0))?;
    if b[nl] == b';' {
        return Some(from + nl);
    }
    let mut i = resume.map_or(nl + 1, |r| r.max(from + nl + 1) - from);
    if let Some(end) = leading_dot_lines(b, i) {
        if target < 2.7 {
            return Some(from + end - 1);
        }
        i = end;
    }
    term(skip_trivia(b, i)).map(|i| from + i)
}

/// Whether the parser gem's lexer continues the expression ending at `from` with the leading `.`
/// or `&.` at `dot` (lexer.rl's leading_dot).
fn joins_leading_dot(text: &str, from: usize, dot: usize, target: f64) -> bool {
    let b = &text.as_bytes()[from..dot];
    let i = skip_trivia(b, 0);
    if i == b.len() {
        return true;
    }
    if b[i] != b'\n' {
        return false;
    }
    let i = match leading_dot_lines(b, i + 1) {
        Some(_) if target < 2.7 => return false,
        Some(end) => end,
        None => i + 1,
    };
    b[i..].iter().all(|c| LEX_SPACE.contains(c))
}

/// A 7-byte identifier for an `__END__` the parser gem reads as one (`identifier_data_marker`),
/// used nowhere in `text`.
pub fn end_stand_in(text: &str) -> Option<String> {
    (b'a'..=b'z').map(|c| format!("__END_{}", c as char)).find(|n| !text.contains(n.as_str()))
}

/// Whether the parser gem's lexer is in its line_begin state at the line of `tokens[i]` (where it
/// reads `__END__` as the data marker).
///
/// line_begin follows a significant newline (or `;`, or the start of the file) and a newline the
/// lexer skips in its expr_value state: after a binary or assignment operator other than `=`, `?`,
/// `do`, a block's `{` or `|params|`. After `=`, `,`, `(` (a def's too), `[`, a hash's `{`, `.` or
/// `::`, or a ternary's `:` (#368), it reads `__END__` as an identifier, and so after a `\` line continuation (no newline at
/// all).
// ponytail: an approximation of lexer.rl's transitions from Prism's lexer states, checked against
// RuboCop on the contexts above; a context not listed may still differ.
fn line_begin(text: &str, tokens: &[Token], i: usize) -> bool {
    let skipped = |k: &str| matches!(k, "COMMENT" | "IGNORED_NEWLINE" | "EMBDOC_BEGIN" | "EMBDOC_LINE" | "EMBDOC_END");
    let prev = tokens[..i].iter().rposition(|p| !skipped(p.kind));
    // The `|` at `j` closes a block's parameters (`{ |a, b|`, `do |a|`).
    let block_params_end = |j: usize| {
        tokens[..j].iter().rposition(|x| x.kind == "PIPE").is_some_and(|k| {
            k > 0
                && matches!(
                    tokens[k - 1].kind,
                    "BRACE_LEFT"
                        | "BRACE_LEFT_ARGUMENT"
                        | "BRACE_LEFT_HASH"
                        | "KEYWORD_DO"
                        | "KEYWORD_DO_BLOCK"
                        | "KEYWORD_DO_LAMBDA"
                )
        })
    };
    prev.is_none_or(|j| {
        let p = &tokens[j];
        let line = text[..tokens[i].start].trim_end_matches([' ', '\t', '\x0b', '\x0c']).len();
        let gap = &text[p.end.min(line)..line];
        let continued = gap.ends_with("\\\n") || gap.ends_with("\\\r\n");
        !continued
            && (matches!(p.kind, "NEWLINE" | "NEWLINE_TERMINATOR" | "SEMICOLON")
                || p.state & NEWLINE_IGNORED == 0
                || (p.kind == "PIPE" && block_params_end(j))
                || (p.state & (EXPR_BEG | EXPR_LABEL) == EXPR_BEG
                    && (p.kind != "EQUAL" && !p.kind.ends_with("_EQUAL")
                        || matches!(
                            p.kind,
                            "EQUAL_EQUAL" | "EQUAL_EQUAL_EQUAL" | "BANG_EQUAL" | "LESS_EQUAL" | "GREATER_EQUAL"
                        ))
                    && !matches!(
                        p.kind,
                        "PIPE"
                            | "TILDE"
                            | "BANG"
                            | "COMMA"
                            | "BRACE_LEFT"
                            | "BRACE_LEFT_ARGUMENT"
                            | "BRACE_LEFT_HASH"
                            | "UCOLON_COLON"
                            | "COLON"
                    )
                    || matches!(p.kind, "BRACE_LEFT" | "BRACE_LEFT_ARGUMENT" | "BRACE_LEFT_HASH")
                        && p.state & EXPR_LABEL == 0))
    })
}

/// NULs (and ^D, ^Z: lexer.rl's `c_eof` too, #543) the parser gem's lexer ends a heredoc line at,
/// where that makes a terminator line (Prism reads them as text): in ` \0 SQL` or `  SQL\0` the
/// segment between NULs and newlines is the `SQL` terminator, its leading spaces and tabs allowed
/// (a plain heredoc's too, which `plain_heredoc_terminator` then ends there for Prism) (#247).
/// Parse a copy with these NULs made newlines, written back once parsed. `in_bodies`: only on
/// lines inside a string Prism lexed (a heredoc a later terminator closes for Prism, #544;
/// elsewhere a NUL ends the input for both).
// ponytail: any string's content counts as a heredoc body; a NUL + terminator line inside a
// multi-line plain string is not modelled.
pub fn heredoc_nul_breaks(text: &str, tokens: &[Token], in_bodies: bool) -> Vec<usize> {
    // A set, so each segment costs one lookup however many heredocs the file opens (a file with
    // many heredocs and many NUL segments must stay linear).
    let mut ids: HashSet<&str> = HashSet::new();
    for t in tokens.iter().filter(|t| t.kind == "HEREDOC_START") {
        let Some(s) = text.get(t.start..t.end).and_then(|s| s.strip_prefix("<<")) else { continue };
        let s = s.strip_prefix(['~', '-']).unwrap_or(s);
        ids.insert(s.trim_matches(['\'', '"', '`']));
    }
    let has_ids = !ids.is_empty();
    let mut contents: Vec<(usize, usize)> =
        tokens.iter().filter(|t| in_bodies && t.kind == "STRING_CONTENT").map(|t| (t.start, t.end)).collect();
    contents.sort_unstable();
    let in_string = |o: usize| {
        let i = contents.partition_point(|c| c.1 <= o);
        contents.get(i).is_some_and(|c| c.0 <= o)
    };
    let mut out = Vec::new();
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches('\n');
        if has_ids && body.contains(['\0', '\x04', '\x1a']) && (!in_bodies || in_string(start)) {
            let mut seg_start = start;
            for seg in body.split(['\0', '\x04', '\x1a']) {
                let seg_end = seg_start + seg.len();
                let closes = ids.contains(seg.trim_start_matches([' ', '\t']));
                if closes {
                    if seg_start > start {
                        out.push(seg_start - 1);
                    }
                    if seg_end < start + body.len() {
                        out.push(seg_end);
                    }
                }
                seg_start = seg_end + 1;
            }
        }
        start += line.len();
    }
    out
}

/// Tokens in source order (the lexers emit a heredoc's body right after its opener).
fn by_start(toks: &[Tok]) -> Vec<Tok> {
    let mut sorted = toks.to_vec();
    sorted.sort_by_key(|t| t.start);
    sorted
}

/// Where the parser gem reports a semantic error Prism also finds: a circular argument reference
/// at the parameter's first read in its default value (Prism: at the parameter).
pub fn semantic_location(kind: &str, start: usize, end: usize, tokens: &[Token], text: &str) -> (usize, usize) {
    if matches!(kind, "class_name" | "module_name") {
        // The builder reports the cname token (`bar` of `class Foo::bar`).
        let name = tokens.iter().rfind(|t| t.start >= start && t.start < end.max(start + 1));
        return name.map_or((start, end), |t| (t.start, t.end));
    }
    if kind != "parameter_circular" {
        return (start, end);
    }
    let name = text.get(start..end).unwrap_or("");
    let mut rest =
        tokens.iter().filter(|t| t.start >= end && !matches!(t.kind, "COMMENT" | "IGNORED_NEWLINE")).peekable();
    while let Some(t) = rest.next() {
        let write = rest.peek().is_some_and(|n| matches!(parser_type(n.kind), Some("tEQL" | "tOP_ASGN")));
        if t.kind == "IDENTIFIER" && text.get(t.start..t.end) == Some(name) && !write {
            return (t.start, t.end);
        }
    }
    (start, end)
}

/// Where the parser gem's lexer raises "unterminated string meets end of file": the opener of the
/// innermost string-like literal (string, symbol, regexp, xstring, %w/%i list) still open at the
/// end of the input. Prism reports some of these at the end of the file, others with their own
/// error kinds (`regexp_term`, `list_w_lower_term`, ...). Returns (outermost, innermost) opener:
/// Prism's errors from the outer literal left open are not the parser gem's.
/// `kinds` are Prism's error kinds; only one about a literal left open triggers the check.
pub fn unterminated_literal<'a>(mut kinds: impl Iterator<Item = &'a str>, tokens: &[Token]) -> Option<(usize, usize)> {
    let literal_eof = |k: &str| {
        matches!(
            k,
            "string_literal_eof" | "string_literal_term" | "string_interpolated_term" | "regexp_term" | "xstring_term"
        ) || k.starts_with("symbol_term_")
            || (k.starts_with("list_") && k.ends_with("_term"))
    };
    if !kinds.any(literal_eof) {
        return None;
    }
    let mut open: Vec<usize> = Vec::new();
    for (i, t) in tokens.iter().enumerate() {
        let next = tokens.get(i + 1).map_or("", |n| n.kind);
        match t.kind {
            // `:foo`, `:%`: a one-token symbol (no content or end follows its SYMBOL_BEGIN).
            "SYMBOL_BEGIN" if !matches!(next, "STRING_CONTENT" | "EMBEXPR_BEGIN" | "EMBVAR" | "STRING_END" | "EOF") => {
            }
            "STRING_BEGIN" | "SYMBOL_BEGIN" | "REGEXP_BEGIN" | "BACKTICK" | "XSTRING_BEGIN" | "PERCENT_LOWER_X"
            | "PERCENT_LOWER_W" | "PERCENT_UPPER_W" | "PERCENT_LOWER_I" | "PERCENT_UPPER_I" => open.push(t.start),
            // Code again: the input ending there is the grammar's error, not the literal's.
            "EMBEXPR_BEGIN" => open.push(usize::MAX),
            "STRING_END" | "REGEXP_END" | "LABEL_END" | "EMBEXPR_END" => {
                open.pop();
            }
            "__END__" => break,
            _ => {}
        }
    }
    let outer = *open.iter().find(|&&o| o != usize::MAX)?;
    open.last().filter(|&&o| o != usize::MAX).map(|&inner| (outer, inner))
}

/// `@`, `@@` or `$` without a name: the lexer's fatal "unexpected `@'" ends the parse there.
pub fn bare_variable(kind: &str, start: usize, text: &str) -> bool {
    // Bytes: Prism can place an error inside a multibyte character (#250).
    let after = text.as_bytes()[start..].iter().find(|b| !matches!(b, b'@' | b'$'));
    match kind.trim_end_matches("_3_3") {
        "incomplete_variable_instance" | "incomplete_variable_class" => !after.is_some_and(|c| c.is_ascii_digit()),
        "invalid_variable_global" | "instance_variable_bare" | "class_variable_bare" | "global_variable_bare" => true,
        _ => false,
    }
}

/// Prism's `class_name`/`module_name` when the parser gem fails the grammar instead of reporting
/// it from the builder: Some(offset of the failing token). The gem's `cpath` reaches the builder's
/// "must be a constant literal" check only for a `tIDENTIFIER` cname (`class foo`, `Foo::bar`,
/// `::foo`); a token that cannot start a name (`class <x`, `class;`) fails right after the
/// keyword, and any other primary (`class 1`, `class foo.bar`) fails where `::` was expected.
pub fn class_name_failure(kind: &str, start: usize, end: usize, tokens: &[Token]) -> Option<usize> {
    if !matches!(kind, "class_name" | "module_name") {
        return None;
    }
    let code = |t: &&Token| !matches!(t.kind, "COMMENT" | "NEWLINE" | "NEWLINE_TERMINATOR" | "IGNORED_NEWLINE");
    let at_keyword = tokens.iter().any(|t| t.start == start && matches!(t.kind, "KEYWORD_CLASS" | "KEYWORD_MODULE"));
    if at_keyword {
        // The lexer skips newlines after `class`/`module` (EXPR_CLASS), not `;`.
        return tokens.iter().filter(code).find(|t| t.start >= end).map(|t| t.start);
    }
    let i = tokens.iter().rposition(|t| t.start < end.max(start + 1) && code(&t))?;
    let prev = tokens[..i].iter().rev().find(code).map(|t| t.kind);
    let cname = matches!(tokens[i].kind, "IDENTIFIER" | "CONSTANT")
        && prev.is_some_and(|k| matches!(k, "KEYWORD_CLASS" | "KEYWORD_MODULE" | "COLON_COLON" | "UCOLON_COLON"));
    if cname {
        return None;
    }
    tokens
        .iter()
        .find(|t| t.start >= tokens[i].end && !matches!(t.kind, "COMMENT" | "IGNORED_NEWLINE"))
        .map(|t| t.start)
}

/// The offset of the token an LALR parser fails on for a Prism syntax error: a write target
/// without `=` fails at the token after it, an unwritable expression at its `=`.
pub fn failure_offset(kind: &str, start: usize, end: usize, tokens: &[Token]) -> usize {
    // Input that ends inside a construct (`if`, `[1,`, `def (`): the token the parser cannot shift
    // is `$end`, for an error about what is missing there and for one located at the EOF token.
    let eof = tokens.iter().map(|t| t.end).max().unwrap_or(start);
    // Prism 2.x puts its EOF token (and the errors there) before a data marker's `__END__`.
    if tokens.iter().any(|t| t.kind == "EOF" && t.start == start) && kind.contains("unexpected") {
        return eof;
    }
    let only_trivia_from = |from: usize| {
        !tokens.iter().any(|t| {
            t.start >= from
                && !matches!(
                    t.kind,
                    "NEWLINE"
                        | "NEWLINE_TERMINATOR"
                        | "IGNORED_NEWLINE"
                        | "COMMENT"
                        | "EOF"
                        | "EMBDOC_BEGIN"
                        | "EMBDOC_LINE"
                        | "EMBDOC_END"
                )
        })
    };
    // `not` without its operand, located at the `not` or at what follows it: fails on the next token.
    if kind == "not_expression" {
        let skipped =
            |k| matches!(k, "KEYWORD_NOT" | "NEWLINE" | "NEWLINE_TERMINATOR" | "IGNORED_NEWLINE" | "COMMENT" | "EOF");
        return tokens.iter().find(|t| t.start >= start && !skipped(t.kind)).map_or(eof, |t| t.start);
    }
    let code = |t: &&Token| !matches!(t.kind, "NEWLINE" | "NEWLINE_TERMINATOR" | "IGNORED_NEWLINE" | "COMMENT");
    let next_code = |from: usize| tokens.iter().filter(code).find(|t| t.start >= from).map_or(eof, |t| t.start);
    match kind {
        // A significant newline right there is a token of its own (tNL).
        "for_in" | "begin_upcase_brace" | "end_upcase_brace" | "hash_rocket" | "lambda_open" => {
            // (`->(a` misses its `)` first.)
            let open_paren = || {
                let opener = tokens.iter().rposition(|t| t.start < start && t.kind == "MINUS_GREATER");
                opener.is_some_and(|i| {
                    let depth = |k: &str| tokens[i..].iter().filter(|t| t.start < start && t.kind == k).count();
                    let opened =
                        tokens[i..].iter().filter(|t| t.start < start && t.kind.starts_with("PARENTHESIS_LEFT"));
                    opened.count() > depth("PARENTHESIS_RIGHT")
                })
            };
            if kind == "lambda_open" && open_paren() {
                return eof;
            }
            if tokens.iter().any(|t| t.kind.starts_with("NEWLINE") && t.start == start) {
                return start;
            }
        }
        // Reported at the opener whatever is wrong inside, which has an error of its own.
        "pattern_term_brace"
        | "pattern_term_bracket"
        | "pattern_term_paren"
        | "string_interpolated_term"
        | "block_term_brace"
        | "lambda_term_brace"
        | "lambda_term_end"
        | "begin_upcase_term"
        | "conditional_term_else" => {
            return eof;
        }
        // Located at the token before the one that fails.
        "array_expression" | "class_superclass" | "for_index" | "hash_key" => return next_code(end),
        k if k.starts_with("conditional_") && k.ends_with("_predicate") => return next_code(end),
        // `case a` without a clause.
        "case_missing_conditions" => {
            return tokens.iter().find(|t| t.start >= end && t.kind == "KEYWORD_END").map_or(eof, |t| t.start);
        }
        // Nothing but the `)` follows `&` and `...`.
        "parameter_order" => {
            let i = tokens.iter().rposition(|t| t.start < start && t.kind == "COMMA");
            let last = |i: usize| {
                let before = tokens[..i].iter().rev().filter(code).take(2).map(|t| t.kind).collect::<Vec<_>>();
                let block = |k: &str| matches!(k, "AMPERSAND" | "UAMPERSAND");
                before.first().is_some_and(|k| block(k) || k.ends_with("DOT_DOT_DOT"))
                    || (before.first() == Some(&"IDENTIFIER") && before.get(1).is_some_and(|k| block(k)))
            };
            if let Some(i) = i.filter(|&i| last(i)) {
                return tokens[i].start;
            }
        }
        // `foo() = 1`, `a? = 1`: at the `=`.
        "write_target_unexpected" if tokens.iter().any(|t| t.start == start && t.kind == "EQUAL") => return start,
        _ => {}
    }
    // Most errors sit on the construct missing something; these sit on the token that failed.
    let at_failing_token = kind.contains("unexpected")
        || kind.contains("_term")
        || kind.starts_with("expect_eol")
        || matches!(kind, "expect_expression_after_operator" | "expect_message" | "alias_argument" | "hash_value")
        // `[not]`, `foo(1, not)`
        || kind == "expect_lparen_after_not_other"
        // a second `else` up to 2.5 (`runner::useless_elses` blanks the first)
        || kind == "begin_lonely_else";
    let truncated =
        if at_failing_token { only_trivia_from(start) } else { !kind.starts_with("invalid_") && only_trivia_from(end) };
    if truncated {
        return eof;
    }
    if let Some(at) = class_name_failure(kind, start, end, tokens) {
        return at;
    }
    match kind {
        // Located at the `=`, `,`, ... (but `_after_operator` at the failing token); the parser
        // fails on what follows.
        "write_target_unexpected" => end,
        // A trailing `,` in parameters: `f_args` shifts it and fails on the `)` / `|` after it.
        // A unary operator without its operand: fails on the token after it.
        "parameter_wild_loose_comma" | "unary_receiver" => tokens
            .iter()
            .find(|t| {
                t.start >= end && !matches!(t.kind, "NEWLINE" | "NEWLINE_TERMINATOR" | "IGNORED_NEWLINE" | "COMMENT")
            })
            .map_or(end, |t| t.start),
        k if k.starts_with("expect_expression_after_") && k != "expect_expression_after_operator" => end,
        "ternary_expression_true" | "ternary_expression_false" => end,
        // A construct left open, reported at its keyword: the parser fails at the end of the file.
        "def_term" | "class_term" | "module_term" | "begin_term" | "case_term" | "for_term" | "while_term"
        | "until_term" | "conditional_term" | "block_term_end" | "lambda_term_end"
            if tokens.iter().any(|t| t.start == start && t.kind.starts_with("KEYWORD_")) =>
        {
            tokens.iter().map(|t| t.end).max().unwrap_or(start)
        }
        // Reported at the `{` whatever is wrong inside: at the latest the parser fails at `$end`.
        "hash_term" => eof,
        "expression_not_writable" => tokens
            .iter()
            .find(|t| t.start >= start && matches!(parser_type(t.kind), Some("tEQL" | "tOP_ASGN")))
            .map_or(start, |t| t.start),
        _ => start,
    }
}

/// Where the parse that resumes at `from` (inside the constructs whose headers are `prefix`) fails
/// first: the earliest Prism error or construct the target rejects, as an offset into `text`.
/// `current`: the tokens the simulation has from `from` on; `Relexed` when that parse reads others.
/// `frames`: where in `prefix` the open constructs start, and their openers in `text`.
/// ponytail: one Prism parse of the rest of the file per resume point, capped by the caller.
#[allow(clippy::too_many_arguments)]
fn first_error_after(
    text: &str,
    prefix: &str,
    from: usize,
    target: f64,
    skip: impl Fn(usize) -> bool,
    blank: &[(usize, usize)],
    current: &[Tok],
    frames: &[(usize, usize)],
) -> (Option<usize>, Vec<usize>, Option<Relexed>) {
    // Heredoc bodies whose opener is before `from` are text, not code: blanked (offsets kept).
    let mut rest = text[from..].to_string();
    for &(s, e) in blank {
        let range = s - from..e - from;
        let spaces: String = rest[range.clone()]
            .chars()
            .map(|c| if c == '\n' { "\n".to_string() } else { " ".repeat(c.len_utf8()) })
            .collect();
        rest.replace_range(range, &spaces);
    }
    let src = format!("{prefix}{rest}");
    let version = crate::config::target_ruby::prism_version(target);
    let (result, tokens) =
        ruby_prism::parse_with_version_and_tokens(src.as_bytes(), version, !crate::source::binary_encoding(text), true);
    let toks = convert(&tokens, &src, target);
    let sorted = by_start(&toks);
    let mut w = Walk { target, text: &src, toks: &sorted, ..Walk::default() };
    w.visit(&result.node());
    let p = prefix.len();
    // `return` directly in the class body recovery left open: the builder's error (and yyerror).
    let sclass = crate::syntax::accepted_offsets(&result);
    let returns = result
        .errors()
        .filter(|e| {
            let s = e.location().start_offset();
            e.type_name() == "return_invalid" && s >= p && !sclass.contains(&s)
        })
        .map(|e| e.location().start_offset() - p + from)
        .collect();
    // Unclosed constructs (errors at the end of the file) are the simulation's `$end` check;
    // semantic errors are not grammar failures (the in_def model covers dynamic constants), and
    // neither are `yield` outside a method or `else` without `rescue` (judged by the simulation).
    let errors = result
        .errors()
        .filter(|e| {
            let k = e.type_name();
            !k.contains("term")
                && (!crate::syntax::is_semantic(k)
                    || class_name_failure(k, e.location().start_offset(), e.location().end_offset(), &tokens).is_some())
                && !matches!(k, "invalid_yield" | "invalid_retry_without_rescue" | "return_invalid")
        })
        .map(|e| failure_offset(e.type_name(), e.location().start_offset(), e.location().end_offset(), &tokens))
        .filter(|&o| !src.get(o..).unwrap_or("").trim().is_empty())
        .collect::<Vec<_>>();
    let first = errors
        .into_iter()
        .chain(w.violations.keys().copied())
        .filter(|&o| o > p && !skip(o - p + from))
        .min()
        .map(|o| o - p + from);
    // The same tokens up to the failure (names aside, which depend on what is open): the
    // simulation keeps its own. A newline counts for nothing here.
    let toks: Vec<Tok> = toks
        .into_iter()
        .filter(|t| t.start >= p)
        .map(|t| Tok { start: t.start - p + from, end: t.end - p + from, ..t })
        .collect();
    let bounds = |toks: &[Tok]| -> Vec<(usize, usize)> {
        let toks = toks.iter().filter(|t| !matches!(t.name, "tNL" | "tLABEL_NL" | "$end"));
        let mut failed = false;
        toks.take_while(|t| !std::mem::replace(&mut failed, first.is_some_and(|f| t.start >= f)))
            .map(|t| (t.start, t.end))
            .collect()
    };
    let (old, new) = (bounds(current), bounds(&toks));
    // ponytail: a heredoc left open (`unterminated_heredoc`) is only read off the whole file.
    let open_heredoc = result.errors().any(|e| e.type_name() == "heredoc_term");
    if old == new || old.first() != new.first() || open_heredoc {
        return (first, returns, None);
    }
    let shift = |o: usize| match o.checked_sub(p) {
        // (An offset the walk leaves open.)
        _ if o == usize::MAX => o,
        Some(o) => o + from,
        None => frames.iter().find(|f| f.0 == o).map_or(usize::MAX, |f| f.1),
    };
    let open_literal = unterminated_literal(result.errors().map(|e| e.type_name()), &tokens)
        .map(|(outer, inner)| (inner, outer, "unterminated string meets end of file".to_string()));
    let bare = result
        .errors()
        .map(|e| (e.type_name(), e.location().start_offset()))
        .filter(|&(k, o)| o >= p && bare_variable(k, o, &src))
        .map(|(_, o)| (o, o, format!("unexpected `{}'", src.get(o..o + 1).unwrap_or(""))))
        .min();
    let lexer_error = open_literal
        .filter(|o| o.1 >= p)
        .into_iter()
        .chain(bare)
        .min_by_key(|e| e.0)
        .map(|(at, outer, msg)| (shift(at), shift(outer), msg));
    (first, returns, Some(Relexed { from, toks, walk: w.shifted(shift), lexer_error }))
}

/// What a resumed parse reads where it lexes the text differently from the parse before it.
struct Relexed {
    /// Where it resumed.
    from: usize,
    toks: Vec<Tok>,
    walk: Walk<'static>,
    /// Where the parser gem's lexer stops (`unterminated_literal`, `bare_variable`): the offset, the
    /// one from which other errors are dropped, and the message.
    lexer_error: Option<(usize, usize, String)>,
}

/// A token as the parser gem's lexer for the target would produce it.
#[derive(Debug, Clone, Copy)]
struct Tok {
    name: &'static str,
    start: usize,
    end: usize,
    /// A `do` right after a command name (lexer state EXPR_CMDARG): kDO whatever cmdarg holds.
    cmd_do: bool,
}

/// Prism token type to parser gem token (Prism::Translation::Parser::Lexer::TYPES); None = skipped.
fn parser_type(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "AMPERSAND" => "tAMPER2",
        "AMPERSAND_AMPERSAND" => "tANDOP",
        "AMPERSAND_DOT" => "tANDDOT",
        "BACK_REFERENCE" => "tBACK_REF",
        "BACKTICK" | "XSTRING_BEGIN" | "PERCENT_LOWER_X" => "tXSTRING_BEG",
        "BANG" => "tBANG",
        "BANG_EQUAL" => "tNEQ",
        "BANG_TILDE" => "tNMATCH",
        "BRACE_LEFT" | "BRACE_LEFT_ARGUMENT" | "BRACE_LEFT_HASH" => "tLCURLY",
        "BRACE_RIGHT" => "tRCURLY",
        "BRACKET_LEFT" => "tLBRACK2",
        "BRACKET_LEFT_ARRAY" => "tLBRACK",
        "BRACKET_LEFT_RIGHT" => "tAREF",
        "BRACKET_LEFT_RIGHT_EQUAL" => "tASET",
        "BRACKET_RIGHT" => "tRBRACK",
        "CARET" => "tCARET",
        "CHARACTER_LITERAL" => "tCHARACTER",
        "CLASS_VARIABLE" => "tCVAR",
        "COLON" => "tCOLON",
        "COLON_COLON" => "tCOLON2",
        "COMMA" => "tCOMMA",
        "CONSTANT" => "tCONSTANT",
        "DOT" => "tDOT",
        "DOT_DOT" => "tDOT2",
        "DOT_DOT_DOT" => "tDOT3",
        "EMBEXPR_BEGIN" => "tSTRING_DBEG",
        "EMBEXPR_END" => "tSTRING_DEND",
        "EMBVAR" => "tSTRING_DVAR",
        "EQUAL" => "tEQL",
        "EQUAL_EQUAL" => "tEQ",
        "EQUAL_EQUAL_EQUAL" => "tEQQ",
        "EQUAL_GREATER" => "tASSOC",
        "EQUAL_TILDE" => "tMATCH",
        "FLOAT" => "tFLOAT",
        "FLOAT_IMAGINARY" | "FLOAT_RATIONAL_IMAGINARY" | "INTEGER_IMAGINARY" | "INTEGER_RATIONAL_IMAGINARY" => {
            "tIMAGINARY"
        }
        "FLOAT_RATIONAL" | "INTEGER_RATIONAL" => "tRATIONAL",
        "GLOBAL_VARIABLE" => "tGVAR",
        "GREATER" => "tGT",
        "GREATER_EQUAL" => "tGEQ",
        "GREATER_GREATER" => "tRSHFT",
        "HEREDOC_START" | "STRING_BEGIN" => "tSTRING_BEG",
        "HEREDOC_END" | "STRING_END" | "REGEXP_END" => "tSTRING_END",
        "IDENTIFIER" => "tIDENTIFIER",
        "INSTANCE_VARIABLE" => "tIVAR",
        "INTEGER" => "tINTEGER",
        "KEYWORD_ALIAS" => "kALIAS",
        "KEYWORD_AND" => "kAND",
        "KEYWORD_BEGIN" => "kBEGIN",
        "KEYWORD_BEGIN_UPCASE" => "klBEGIN",
        "KEYWORD_BREAK" => "kBREAK",
        "KEYWORD_CASE" => "kCASE",
        "KEYWORD_CLASS" => "kCLASS",
        "KEYWORD_DEF" => "kDEF",
        "KEYWORD_DEFINED" => "kDEFINED",
        "KEYWORD_DO" | "KEYWORD_DO_BLOCK" | "KEYWORD_DO_LAMBDA" => "kDO",
        "KEYWORD_DO_LOOP" => "kDO_COND",
        "KEYWORD_END" => "kEND",
        "KEYWORD_END_UPCASE" => "klEND",
        "KEYWORD_ENSURE" => "kENSURE",
        "KEYWORD_ELSE" => "kELSE",
        "KEYWORD_ELSIF" => "kELSIF",
        "KEYWORD_FALSE" => "kFALSE",
        "KEYWORD_FOR" => "kFOR",
        "KEYWORD_IF" => "kIF",
        "KEYWORD_IF_MODIFIER" => "kIF_MOD",
        "KEYWORD_IN" => "kIN",
        "KEYWORD_MODULE" => "kMODULE",
        "KEYWORD_NEXT" => "kNEXT",
        "KEYWORD_NIL" => "kNIL",
        "KEYWORD_NOT" => "kNOT",
        "KEYWORD_OR" => "kOR",
        "KEYWORD_REDO" => "kREDO",
        "KEYWORD_RESCUE" => "kRESCUE",
        "KEYWORD_RESCUE_MODIFIER" => "kRESCUE_MOD",
        "KEYWORD_RETRY" => "kRETRY",
        "KEYWORD_RETURN" => "kRETURN",
        "KEYWORD_SELF" => "kSELF",
        "KEYWORD_SUPER" => "kSUPER",
        "KEYWORD_THEN" => "kTHEN",
        "KEYWORD_TRUE" => "kTRUE",
        "KEYWORD_UNDEF" => "kUNDEF",
        "KEYWORD_UNLESS" => "kUNLESS",
        "KEYWORD_UNLESS_MODIFIER" => "kUNLESS_MOD",
        "KEYWORD_UNTIL" => "kUNTIL",
        "KEYWORD_UNTIL_MODIFIER" => "kUNTIL_MOD",
        "KEYWORD_WHEN" => "kWHEN",
        "KEYWORD_WHILE" => "kWHILE",
        "KEYWORD_WHILE_MODIFIER" => "kWHILE_MOD",
        "KEYWORD_YIELD" => "kYIELD",
        "KEYWORD___ENCODING__" => "k__ENCODING__",
        "KEYWORD___FILE__" => "k__FILE__",
        "KEYWORD___LINE__" => "k__LINE__",
        "LABEL" => "tLABEL",
        "LABEL_END" => "tLABEL_END",
        "LAMBDA_BEGIN" => "tLAMBEG",
        "LESS" => "tLT",
        "LESS_EQUAL" => "tLEQ",
        "LESS_EQUAL_GREATER" => "tCMP",
        "LESS_LESS" => "tLSHFT",
        "METHOD_NAME" => "tFID",
        "MINUS" => "tMINUS",
        "MINUS_GREATER" => "tLAMBDA",
        "NEWLINE" | "NEWLINE_TERMINATOR" => "tNL",
        "NUMBERED_REFERENCE" => "tNTH_REF",
        "PARENTHESIS_LEFT" | "PARENTHESIS_LEFT_GROUPING" => "tLPAREN2",
        "PARENTHESIS_LEFT_PARENTHESES" => "tLPAREN_ARG",
        "PARENTHESIS_RIGHT" => "tRPAREN",
        "PERCENT" => "tPERCENT",
        "PERCENT_LOWER_I" => "tQSYMBOLS_BEG",
        "PERCENT_LOWER_W" => "tQWORDS_BEG",
        "PERCENT_UPPER_I" => "tSYMBOLS_BEG",
        "PERCENT_UPPER_W" => "tWORDS_BEG",
        "PLUS" => "tPLUS",
        "PIPE" => "tPIPE",
        "PIPE_PIPE" => "tOROP",
        "QUESTION_MARK" => "tEH",
        "REGEXP_BEGIN" => "tREGEXP_BEG",
        "SEMICOLON" => "tSEMI",
        "SLASH" => "tDIVIDE",
        "STAR" => "tSTAR2",
        "STAR_STAR" => "tPOW",
        "STRING_CONTENT" => "tSTRING_CONTENT",
        "SYMBOL_BEGIN" => "tSYMBEG",
        "TILDE" => "tTILDE",
        "UAMPERSAND" => "tAMPER",
        "UCOLON_COLON" => "tCOLON3",
        "UDOT_DOT" => "tBDOT2",
        "UDOT_DOT_DOT" => "tBDOT3",
        "UMINUS" => "tUMINUS",
        "UMINUS_NUM" => "tUNARY_NUM",
        "UPLUS" => "tUPLUS",
        "USTAR" => "tSTAR",
        "USTAR_STAR" => "tDSTAR",
        "WORDS_SEP" | "WORDS_SEP_IMPLICIT" => "tSPACE",
        k if k.ends_with("_EQUAL") => "tOP_ASGN",
        _ => return None,
    })
}

/// Token types after which the parser gem lexes `(` as tLPAREN (expression start).
const LPAREN_AFTER: &[&str] = &[
    "kBREAK",
    "tCARET",
    "kCASE",
    "tDIVIDE",
    "kFOR",
    "kIF",
    "kNEXT",
    "kRETURN",
    "kUNTIL",
    "kWHILE",
    "tAMPER",
    "tANDOP",
    "tBANG",
    "tCOMMA",
    "tDOT2",
    "tDOT3",
    "tEQL",
    "tLPAREN",
    "tLPAREN2",
    "tLPAREN_ARG",
    "tLSHFT",
    "tNL",
    "tOP_ASGN",
    "tOROP",
    "tPIPE",
    "tSEMI",
    "tSTRING_DBEG",
    "tUMINUS",
    "tUPLUS",
    "tLCURLY",
];

/// Lexer state bits (pm_lex_state_t, same values as Ripper's).
const EXPR_BEG: u32 = 0x1;
const EXPR_LABEL: u32 = 0x400;
/// EXPR_BEG | EXPR_MID | EXPR_CLASS.
const EXPR_BEG_ANY: u32 = 0x1 | 0x40 | 0x200;
const EXPR_CMDARG: u32 = 0x20;
/// States after which a newline is skipped (EXPR_BEG | EXPR_FNAME | EXPR_DOT | EXPR_CLASS).
const NEWLINE_IGNORED: u32 = 0x1 | 0x80 | 0x100 | 0x200;

/// Trailing comments the parser gem lexes without a tNL after them, by COMMENT start offset: the
/// lexer state skips the newline (`foo( # c`, `x = # c`, `begin # c`), so the expression goes on
/// on the next line. Prism's translation lexer (3.3+) emits a tNL there. A cheap pass on the
/// state before each comment finds the candidates; `convert` decides only for files that have one.
pub fn comments_without_newline(tokens: &[Token], text: &str, target: f64) -> Vec<usize> {
    let mut state = EXPR_BEG;
    let mut candidates = Vec::new();
    for t in tokens {
        match t.kind {
            "COMMENT" if state & NEWLINE_IGNORED != 0 && text.as_bytes().get(t.end) == Some(&b'\n') => {
                candidates.push(t)
            }
            "COMMENT" | "EMBDOC_BEGIN" | "EMBDOC_LINE" | "EMBDOC_END" => {}
            _ => state = t.state,
        }
    }
    if candidates.is_empty() {
        return Vec::new();
    }
    let newlines: std::collections::HashSet<usize> = newline_offsets(tokens, text, target).into_iter().collect();
    candidates.into_iter().filter(|t| !newlines.contains(&t.end)).map(|t| t.start).collect()
}

/// Prism's tokens converted the way Prism::Translation::Parser::Lexer#to_a does for the parts the
/// grammar's error positions depend on (string/symbol merging, `(` and `{` kinds), followed by `$end`.
/// The offsets of the parser gem's tNL tokens (`convert`). After a `\` continuation and a comment
/// line, its tNL is on that comment line (#537).
pub fn newline_offsets(tokens: &[Token], text: &str, target: f64) -> Vec<usize> {
    convert(tokens, text, target).into_iter().filter(|t| t.name == "tNL").map(|t| t.start).collect()
}

/// The embedded documents Prism reads where the parser gem's lexer is not at a point that starts one
/// and lexes `=begin` as tEQL (#534): after `.`, `&.` or `::` (expr_dot), on the line after a `\`
/// continuation, and after the newline ending the statement of `foo (stmt` (the parser sets
/// expr_endarg there). Their `=` offsets, and where the grammar fails: at that `=`, or (an
/// assignable before the `\`: `a \` + `=begin` is `a = begin`) at the `=` of the `=end`.
// ponytail: openers are tracked by brackets and `end` keywords; an endless def inside the
// parenthesis is not.
fn embdoc_eqls(tokens: &[Token], text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    if !text.contains("=begin") {
        return out;
    }
    let trivia = |k: &str| {
        matches!(
            k,
            "COMMENT"
                | "NEWLINE"
                | "NEWLINE_TERMINATOR"
                | "IGNORED_NEWLINE"
                | "EMBDOC_BEGIN"
                | "EMBDOC_LINE"
                | "EMBDOC_END"
        )
    };
    // Unclosed openers: is each a `foo (` (tLPAREN_ARG)?
    let mut open: Vec<bool> = Vec::new();
    let mut prev: Option<&Token> = None;
    // An `a \` + `=begin` document, failing at its `=end`.
    let mut at_end: Option<usize> = None;
    for t in tokens {
        if t.kind == "EMBDOC_END"
            && let Some(begin) = at_end.take()
        {
            out.push((begin, t.start));
        }
        // A one-line document is a `#` comment in the copy (`embdoc_fixups`).
        let one_line = t.kind == "COMMENT" && text[t.start..].starts_with("=begin");
        if (t.kind == "EMBDOC_BEGIN" || one_line)
            && let Some(p) = prev
        {
            let gap = &text[p.end.min(t.start)..t.start];
            let dot = matches!(p.kind, "DOT" | "AMPERSAND_DOT" | "COLON_COLON");
            let continued = gap.trim_start_matches([' ', '\t']) == "\\\n";
            let paren_arg = open.last() == Some(&true)
                && p.kind != "PARENTHESIS_LEFT_PARENTHESES"
                && p.state & NEWLINE_IGNORED == 0
                && (gap.contains('\n') || p.kind == "HEREDOC_END");
            let assignable = matches!(
                p.kind,
                "IDENTIFIER"
                    | "INSTANCE_VARIABLE"
                    | "GLOBAL_VARIABLE"
                    | "CLASS_VARIABLE"
                    | "CONSTANT"
                    | "BRACKET_RIGHT"
                    | "METHOD_NAME"
            );
            // After a `\` newline there is no tNL: the `=` continues the expression.
            if continued && assignable && one_line {
                let end = text[t.start + 6..].find("=end").map_or(t.start, |n| t.start + 6 + n);
                out.push((t.start, end));
            } else if continued && assignable {
                at_end = Some(t.start);
            } else if dot || continued || paren_arg {
                out.push((t.start, t.start));
            }
        }
        if trivia(t.kind) {
            continue;
        }
        match t.kind {
            "PARENTHESIS_LEFT_PARENTHESES" => open.push(true),
            k if k.starts_with("PARENTHESIS_LEFT")
                || k.starts_with("BRACKET_LEFT")
                || matches!(
                    k,
                    "BRACE_LEFT"
                        | "BRACE_LEFT_ARGUMENT"
                        | "BRACE_LEFT_HASH"
                        | "LAMBDA_BEGIN"
                        | "EMBEXPR_BEGIN"
                        | "KEYWORD_IF"
                        | "KEYWORD_UNLESS"
                        | "KEYWORD_WHILE"
                        | "KEYWORD_UNTIL"
                        | "KEYWORD_CASE"
                        | "KEYWORD_DEF"
                        | "KEYWORD_CLASS"
                        | "KEYWORD_MODULE"
                        | "KEYWORD_BEGIN"
                        | "KEYWORD_FOR"
                        | "KEYWORD_DO"
                        | "KEYWORD_DO_BLOCK"
                        | "KEYWORD_DO_LAMBDA"
                ) =>
            {
                open.push(false);
            }
            "PARENTHESIS_RIGHT" | "BRACKET_RIGHT" | "BRACE_RIGHT" | "EMBEXPR_END" | "KEYWORD_END" => {
                open.pop();
            }
            _ => {}
        }
        prev = Some(t);
    }
    out
}

fn convert(tokens: &[Token], text: &str, target: f64) -> Vec<Tok> {
    let mut out: Vec<Tok> = Vec::with_capacity(tokens.len() + 1);
    // Lexer state after the previous token (the start of a file is EXPR_BEG).
    let mut state = EXPR_BEG;
    // Inside a `%w`/`%i` literal.
    let mut qwords = false;
    // Embedded documents the parser gem lexes as code (`embdoc_eqls`), and whether one is open.
    let eqls = embdoc_eqls(tokens, text);
    let mut in_eql_doc = false;
    let mut i = 0;
    while i < tokens.len() {
        let t = tokens[i];
        i += 1;
        if t.kind == "__END__" || t.kind == "EOF" {
            break;
        }
        // `=begin` ... `=end` as tEQL kBEGIN ... tEQL kEND tNL.
        // ponytail: text after `=begin`/`=end` and the lines between are not lexed.
        if matches!(t.kind, "EMBDOC_BEGIN" | "COMMENT") && eqls.iter().any(|e| e.0 == t.start) {
            out.push(Tok { name: "tEQL", start: t.start, end: t.start + 1, cmd_do: false });
            out.push(Tok { name: "kBEGIN", start: t.start + 1, end: t.start + 6, cmd_do: false });
            if t.kind == "COMMENT" {
                // `=begin=end` on one line.
                let e = text[t.start + 6..].find("=end").map_or(t.start + 6, |n| t.start + 6 + n);
                out.push(Tok { name: "tEQL", start: e, end: e + 1, cmd_do: false });
                out.push(Tok { name: "kEND", start: e + 1, end: e + 4, cmd_do: false });
                let nl = text[t.start..].find('\n').map_or(text.len(), |n| t.start + n);
                out.push(Tok { name: "tNL", start: nl, end: nl + 1, cmd_do: false });
                state = EXPR_BEG;
            } else {
                in_eql_doc = true;
            }
            continue;
        }
        if in_eql_doc && matches!(t.kind, "EMBDOC_LINE" | "EMBDOC_END") {
            if t.kind == "EMBDOC_END" {
                out.push(Tok { name: "tEQL", start: t.start, end: t.start + 1, cmd_do: false });
                out.push(Tok { name: "kEND", start: t.start + 1, end: t.start + 4, cmd_do: false });
                let nl = text[t.start..t.end].find('\n').map_or(t.end, |n| t.start + n);
                out.push(Tok { name: "tNL", start: nl, end: nl + 1, cmd_do: false });
                (in_eql_doc, state) = (false, EXPR_BEG);
            }
            continue;
        }
        let state_before = state;
        if !matches!(t.kind, "COMMENT" | "EMBDOC_BEGIN" | "EMBDOC_LINE" | "EMBDOC_END") {
            state = t.state;
        }
        // The newline Prism ignores before comment lines and a leading `.`/`&.` (2.7+ only).
        if target < 2.7
            && t.kind == "IGNORED_NEWLINE"
            && state_before & NEWLINE_IGNORED == 0
            && tokens.get(i).is_some_and(|n| n.kind == "COMMENT")
        {
            out.push(Tok { name: "tNL", start: t.start, end: t.end, cmd_do: false });
            state = EXPR_BEG;
            continue;
        }
        let Some(mut name) = parser_type(t.kind) else { continue };
        let mut end = t.end;
        // `&.` where a statement starts: the lexer reads `&` (tAMPER) and then `.`.
        if name == "tANDDOT" && out.last().is_none_or(|p| p.name == "tNL") {
            (name, end) = ("tAMPER", t.start + 1);
        }
        let next = |k: usize| tokens.get(k).map_or("", |t| t.kind);
        match name {
            "tSTRING_BEG" if t.kind == "STRING_BEGIN" => {
                let quote = text.get(t.start..t.end).unwrap_or("");
                if (quote == "'" || quote == "\"") && next(i) == "STRING_END" {
                    name = "tSTRING";
                    end = tokens[i].end;
                    // The state after the string (its end), not after its opening quote (#537).
                    state = tokens[i].state;
                    i += 1;
                } else if (quote == "'" || quote == "\"") && next(i) == "STRING_CONTENT" && next(i + 1) == "STRING_END"
                {
                    let content = text.get(tokens[i].start..tokens[i].end).unwrap_or("");
                    // Lexer#simplify_string?: one line, or (double quotes) every line continued.
                    let simple = if quote == "'" {
                        !content.contains('\n')
                    } else {
                        content.split_inclusive('\n').all(|l| {
                            let body = l.trim_end_matches(['\n', '\r']);
                            !l.ends_with('\n') || (body.len() - body.trim_end_matches('\\').len()) % 2 == 1
                        })
                    };
                    if simple {
                        name = "tSTRING";
                        end = tokens[i + 1].end;
                        state = tokens[i + 1].state;
                        i += 2;
                    }
                }
            }
            "tSYMBEG" => {
                if !matches!(next(i), "STRING_CONTENT" | "EMBEXPR_BEGIN" | "EMBVAR" | "STRING_END" | "") {
                    name = "tSYMBOL";
                    end = tokens[i].end;
                    // The state after the name, not after the `:` (#557).
                    state = tokens[i].state;
                    i += 1;
                }
            }
            // `a && && b`: two `&` for the lexer where an expression starts.
            "tANDOP" if t.kind == "AMPERSAND_AMPERSAND" && state_before & EXPR_BEG_ANY != 0 => {
                (name, end) = ("tAMPER", t.start + 1);
            }
            // (Not after an operator method name: `alias % {`. Nor after a dot.)
            "tLCURLY" if out.last().is_some_and(|p| matches!(p.name, "tDOT" | "tANDDOT")) => {}
            "tLCURLY"
                if t.state == EXPR_BEG | EXPR_LABEL
                    && !out.len().checked_sub(2).is_some_and(|k| matches!(out[k].name, "kALIAS" | "kUNDEF")) =>
            {
                name = "tLBRACE"
            }
            // The translator's list misses keywords like `in`; an expression-start lexer state
            // gives tLPAREN as well.
            "tLPAREN2"
                if out.last().is_none_or(|p| LPAREN_AFTER.contains(&p.name)) || state_before & EXPR_BEG_ANY != 0 =>
            {
                name = "tLPAREN"
            }
            // After a label the parser gem's lexer is in expr_labelarg/expr_beg: a spaced `(` is
            // tLPAREN, not a command argument's, also on a later line (#519).
            "tLPAREN_ARG"
                if tokens[..i - 1]
                    .iter()
                    .rfind(|p| !matches!(p.kind, "IGNORED_NEWLINE" | "COMMENT"))
                    .is_some_and(|p| matches!(p.kind, "LABEL" | "LABEL_END")) =>
            {
                name = "tLPAREN"
            }
            "tFID" if out.last().is_some_and(|p| p.name == "kDEF") => name = "tIDENTIFIER",
            // A method name (`def for`, `x.class`, `A::end`): it opens or closes nothing.
            // ponytail: the parser gem keeps the keyword token after `def` (`fname: reswords`).
            k if k.starts_with('k')
                && out.last().is_some_and(|p| matches!(p.name, "kDEF" | "tDOT" | "tANDDOT" | "tCOLON2")) =>
            {
                name = "tIDENTIFIER"
            }
            // See `backslash_before_cr`.
            "tSEMI" if text.as_bytes()[t.start] == b'\n' => name = "tNL",
            "kDO" => {
                let lambda = out.iter().rev().find(|p| matches!(p.name, "kDO_LAMBDA" | "tLAMBDA" | "tLAMBEG"));
                if lambda.is_some_and(|p| p.name == "tLAMBDA") {
                    name = "kDO_LAMBDA";
                }
            }
            // Beginless-range tokens exist from 2.7, and only at the start of an expression
            // (`def foo ...` lexes tDOT3).
            "tBDOT2" if target < 2.7 || state_before & EXPR_BEG_ANY == 0 => name = "tDOT2",
            "tBDOT3" if target < 2.7 || state_before & EXPR_BEG_ANY == 0 => name = "tDOT3",
            _ => {}
        }
        // The parser gem's expr_cmdarg: a name lexed at a command start (file start, after a
        // newline, `;`, `(`, a block opener or a statement keyword; not after `|params|`, where
        // Prism's lexer state says EXPR_CMDARG too).
        let cmd_do = name == "kDO"
            && state_before & EXPR_CMDARG != 0
            && matches!(out.last().map(|p| p.name), Some("tIDENTIFIER" | "tFID" | "tCONSTANT"))
            && out.len().checked_sub(2).map(|k| out[k].name).is_none_or(|p| {
                matches!(
                    p,
                    "tNL"
                        | "tSEMI"
                        | "kDO"
                        | "kDO_BLOCK"
                        | "kDO_LAMBDA"
                        | "tLCURLY"
                        | "tLAMBEG"
                        | "tLPAREN"
                        | "tLPAREN2"
                        | "tLPAREN_ARG"
                        | "kTHEN"
                        | "kELSE"
                        | "kBEGIN"
                        | "kENSURE"
                        | "kIF"
                        | "kUNLESS"
                        | "kWHILE"
                        | "kUNTIL"
                        | "kAND"
                        | "kOR"
                        | "kNOT"
                        | "kRETURN"
                )
            });
        match name {
            "tQWORDS_BEG" | "tQSYMBOLS_BEG" => qwords = true,
            "tSTRING_END" => qwords = false,
            // The parser gem's `%w`/`%i` word scanner ends a word at a raw NUL, ^D or ^Z (its
            // `c_eof`) without a tSPACE: a character other than whitespace right after it starts a
            // second tSTRING_CONTENT (`diagnostics` reports it, #322).
            "tSTRING_CONTENT" if qwords => {
                let mut start = t.start;
                for (k, _) in text[t.start..end].match_indices(['\0', '\x04', '\x1a']) {
                    let next = t.start + k + 1;
                    if next < end && !crate::helpers::parser_tokens::is_ruby_space(text.as_bytes()[next]) {
                        out.push(Tok { name, start, end: next, cmd_do });
                        start = next;
                    }
                }
                out.push(Tok { name, start, end, cmd_do });
                continue;
            }
            _ => {}
        }
        out.push(Tok { name, start: t.start, end, cmd_do });
        // A label ending its line: the newline is a tNL when the parser's in_kwarg flag is set
        // (see `simulate`), else skipped.
        if name == "tLABEL" {
            let rest = &text[end..];
            let line = &rest[..rest.find('\n').unwrap_or(rest.len())];
            let code = line.find('#').map_or(line, |c| &line[..c]);
            if code.trim().is_empty() && end + line.len() < text.len() {
                let nl = end + line.len();
                out.push(Tok { name: "tLABEL_NL", start: nl, end: nl + 1, cmd_do: false });
            }
        }
    }
    out.push(Tok { name: "$end", start: text.len(), end: text.len(), cmd_do: false });
    out
}

/// (start, end, message) of a diagnostic.
pub type Diagnostic = (usize, usize, String);

/// The parser gem's lexer on the first heredoc Prism reports unterminated (`heredoc_term`; `open`
/// holds the error offsets): (offset from which Prism-based diagnostics are dropped, the
/// diagnostics the lexer gives instead). Its heredoc rule needs a newline after the identifier, so
/// on a last line without one `<<'EOS'` is "unterminated heredoc id", after which the closing quote
/// opens a string that meets the end of the file; `<<'EOS` stops lexing (`$end` is unexpected
/// where a value is); a bare `<<EOS` is tLSHFT, unexpected where a value is. With a newline the
/// body runs to the end of the file: the fatal string_eof at the opener.
// ponytail: a bare `<<EOS` after a value (`foo <<EOS` at the end of a file) is a valid shift in
// the parser gem, which builds another AST; that case is left to the Prism-based diagnostics.
pub fn unterminated_heredoc(tokens: &[Token], text: &str, open: &[usize]) -> Option<(usize, Vec<Diagnostic>)> {
    let i =
        tokens.iter().position(|t| t.kind == "HEREDOC_START" && open.iter().any(|&o| o >= t.start && o <= t.end))?;
    let (s, e) = (tokens[i].start, tokens[i].end);
    let eof = |msg: &str, at: usize| (at, at + 1, msg.to_string());
    if text[e..].contains('\n') {
        return Some((s, vec![eof("unterminated string meets end of file", s)]));
    }
    let wants_value = tokens[..i]
        .iter()
        .rev()
        .find(|t| !matches!(t.kind, "COMMENT" | "IGNORED_NEWLINE" | "EMBDOC_BEGIN" | "EMBDOC_LINE" | "EMBDOC_END"))
        .is_none_or(|t| t.state & EXPR_BEG_ANY != 0);
    let opener = text.get(s..e).unwrap_or("");
    let id = opener.trim_start_matches('<').trim_start_matches(['-', '~']);
    let Some(quote) = id.chars().next().filter(|c| matches!(c, '\'' | '"' | '`')) else {
        return wants_value.then(|| (s, vec![(s, s + 2, "unexpected token tLSHFT".to_string())]));
    };
    let mut out = vec![eof("unterminated heredoc id", s)];
    if id.len() > 1 && id.ends_with(quote) {
        out.push(eof("unterminated string meets end of file", e - 1));
    } else if wants_value {
        out.push((text.len().saturating_sub(1), text.len(), "unexpected token $end".to_string()));
    }
    Some((s, out))
}

/// Tokens a statement can start with (FIRST(stmt) in the parser gem's grammars): where racc resumes
/// after discarding tokens.
fn starts_stmt(name: &str) -> bool {
    matches!(
        name,
        "tIDENTIFIER"
            | "tFID"
            | "tCONSTANT"
            | "tIVAR"
            | "tGVAR"
            | "tCVAR"
            | "tBACK_REF"
            | "tNTH_REF"
            | "tINTEGER"
            | "tFLOAT"
            | "tRATIONAL"
            | "tIMAGINARY"
            | "tCHARACTER"
            | "tSTRING"
            | "tSTRING_BEG"
            | "tXSTRING_BEG"
            | "tREGEXP_BEG"
            | "tWORDS_BEG"
            | "tQWORDS_BEG"
            | "tSYMBOLS_BEG"
            | "tQSYMBOLS_BEG"
            | "tSYMBEG"
            | "tSYMBOL"
            | "tLPAREN"
            | "tLPAREN_ARG"
            | "tLBRACK"
            | "tLBRACE"
            | "tLAMBDA"
            | "tCOLON3"
            | "tUMINUS"
            | "tUNARY_NUM"
            | "tUPLUS"
            | "tBANG"
            | "tTILDE"
            | "tSTAR"
            | "tBDOT2"
            | "tBDOT3"
            | "kALIAS"
            | "kUNDEF"
            | "klBEGIN"
            | "klEND"
            | "kBEGIN"
            | "kIF"
            | "kUNLESS"
            | "kWHILE"
            | "kUNTIL"
            | "kCASE"
            | "kFOR"
            | "kDEF"
            | "kCLASS"
            | "kMODULE"
            | "kRETURN"
            | "kBREAK"
            | "kNEXT"
            | "kREDO"
            | "kRETRY"
            | "kYIELD"
            | "kSUPER"
            | "kSELF"
            | "kNIL"
            | "kTRUE"
            | "kFALSE"
            | "kNOT"
            | "kDEFINED"
            | "k__FILE__"
            | "k__LINE__"
            | "k__ENCODING__"
    )
}

/// The token that closes a construct opened by `name`, if `name` opens one.
fn closer_of(name: &str) -> Option<&'static str> {
    Some(match name {
        "tLPAREN" | "tLPAREN2" | "tLPAREN_ARG" => "tRPAREN",
        "tLBRACK" | "tLBRACK2" => "tRBRACK",
        "tLBRACE" | "tLCURLY" | "tLAMBEG" => "tRCURLY",
        "tSTRING_DBEG" => "tSTRING_DEND",
        "kDEF" | "kCLASS" | "kMODULE" | "kIF" | "kUNLESS" | "kWHILE" | "kUNTIL" | "kCASE" | "kFOR" | "kBEGIN"
        | "kDO" | "kDO_LAMBDA" => "kEND",
        _ => return None,
    })
}

/// Tokens that end an expression.
fn ends_expr(name: &str) -> bool {
    matches!(
        name,
        "tIDENTIFIER"
            | "tFID"
            | "tCONSTANT"
            | "tIVAR"
            | "tGVAR"
            | "tCVAR"
            | "tBACK_REF"
            | "tNTH_REF"
            | "tINTEGER"
            | "tFLOAT"
            | "tRATIONAL"
            | "tIMAGINARY"
            | "tCHARACTER"
            | "tSTRING"
            | "tSTRING_END"
            | "tSYMBOL"
            | "tRPAREN"
            | "tRBRACK"
            | "tRCURLY"
            | "kEND"
            | "kSELF"
            | "kNIL"
            | "kTRUE"
            | "kFALSE"
            | "kREDO"
            | "kRETRY"
            | "k__FILE__"
            | "k__LINE__"
            | "k__ENCODING__"
            | "tLABEL_END"
    )
}

/// Tokens after which the end of the file is unexpected (`a.`, `a +`, `a,`).
fn wants_operand(name: &str) -> bool {
    matches!(
        name,
        "tDOT"
            | "tANDDOT"
            | "tCOLON2"
            | "tCOMMA"
            | "tEQL"
            | "tOP_ASGN"
            | "tANDOP"
            | "tOROP"
            | "kAND"
            | "kOR"
            | "tPLUS"
            | "tMINUS"
            | "tSTAR2"
            | "tDIVIDE"
            | "tPOW"
            | "tPERCENT"
            | "tPIPE"
            | "tAMPER2"
            | "tCARET"
            | "tLSHFT"
            | "tRSHFT"
            | "tLT"
            | "tGT"
            | "tLEQ"
            | "tGEQ"
            | "tEQ"
            | "tNEQ"
            | "tEQQ"
            | "tMATCH"
            | "tNMATCH"
            | "tCMP"
            | "tASSOC"
            | "tEH"
    )
}

fn is_closer(name: &str) -> bool {
    matches!(name, "tRPAREN" | "tRBRACK" | "tRCURLY" | "tSTRING_DEND" | "kEND")
}

#[derive(Default, Clone)]
struct Walk<'t> {
    target: f64,
    text: &'t str,
    toks: &'t [Tok],
    /// Start offsets of the tokens the target's grammar fails on -> start of the construct that
    /// makes them fail (after error recovery resumes inside it, the parse differs and they do not).
    violations: HashMap<usize, usize>,
    /// Starts of the enclosing constructs violations belong to (call name, `[`, `{`, `def`, ...).
    ctx: Vec<usize>,
    /// Opener token start -> offset from which an error stays inside the construct (its statement
    /// body has begun, so racc finds an `error` shift there).
    body: HashMap<usize, usize>,
    /// `def` keywords of endless methods (no `end` to match).
    endless: HashSet<usize>,
    /// Mid keyword (`then`, `else`, `when`, `in`, `rescue`, `ensure`, `elsif`, loop `do`) -> opener of
    /// the construct it belongs to.
    owner: HashMap<usize, usize>,
    /// `...` call argument -> the forwarding `def` (3.0+ grammars check the def declares it).
    forwarding: HashMap<usize, usize>,
    /// Openers of the enclosing constructs that own `rescue`/`else`/`ensure` clauses.
    owners: Vec<usize>,
    /// Enclosing `def`s: (keyword offset, declares `...`).
    defs: Vec<(usize, bool)>,
    /// Constant assignment operator -> the target's range (`dynamic constant assignment` in a def).
    const_writes: HashMap<usize, (usize, usize)>,
    /// Inside a def's body (not reset by blocks; a `class << x` body resets it).
    in_def: bool,
    /// The innermost def's keyword when it is endless (`def f = ...`), which `simulate`'s in_def
    /// model has no frame for.
    in_endless: Option<usize>,
    /// Constant assignment operator in an endless def's body (#354) -> the def's keyword.
    endless_const_writes: HashMap<usize, usize>,
    /// An op-assign to a plain constant in a def (`CONST ||= 1`): Prism accepts it, the parser
    /// gem's `assignable` reports `dynamic constant assignment`, which `simulate` emits.
    dynamic_const: bool,
    /// `do` keywords that are kDO_BLOCK.
    do_block: HashSet<usize>,
    /// `{` keywords the lexer gives as tLBRACE_ARG (a block on an index call: `a[k] {`).
    brace_arg: HashSet<usize>,
    /// Openers whose header takes the term before the body (`class A < B` + newline, `def a b` +
    /// newline, `if a` + newline / `then`, ...): right after it the parser is in the body's first
    /// state, where `stmts: error stmt` starts.
    term_headers: HashSet<usize>,
    /// Start -> end of command-call arguments (`foo a, b`), around which the parser pushes cmdarg.
    cmd_args: HashMap<usize, usize>,
    /// Heredocs: (opener start, body and terminator range).
    heredocs: Vec<(usize, (usize, usize))>,
    /// Builder errors the target's parser gem reports where Prism does not: (start, end, message).
    semantic: Vec<(usize, usize, String)>,
}

impl Walk<'_> {
    /// What the simulation reads of this walk, with its offsets moved by `at`.
    fn shifted(&self, at: impl Fn(usize) -> usize) -> Walk<'static> {
        let map = |m: &HashMap<usize, usize>| m.iter().map(|(&k, &v)| (at(k), at(v))).collect();
        let set = |s: &HashSet<usize>| s.iter().map(|&o| at(o)).collect();
        Walk {
            violations: map(&self.violations),
            body: map(&self.body),
            endless: set(&self.endless),
            owner: map(&self.owner),
            forwarding: map(&self.forwarding),
            const_writes: self.const_writes.iter().map(|(&k, v)| (at(k), (at(v.0), at(v.1)))).collect(),
            endless_const_writes: map(&self.endless_const_writes),
            do_block: set(&self.do_block),
            brace_arg: set(&self.brace_arg),
            term_headers: set(&self.term_headers),
            cmd_args: map(&self.cmd_args),
            heredocs: self.heredocs.iter().map(|h| (at(h.0), (at(h.1.0), at(h.1.1)))).collect(),
            ..Walk::default()
        }
    }

    /// Takes `new`'s constructs from offset `from` on.
    fn replace_from(&mut self, from: usize, new: Walk) {
        fn map<V>(old: &mut HashMap<usize, V>, new: HashMap<usize, V>, from: usize) {
            old.retain(|&k, _| k < from);
            old.extend(new.into_iter().filter(|e| e.0 >= from && e.0 != usize::MAX));
        }
        fn set(old: &mut HashSet<usize>, new: HashSet<usize>, from: usize) {
            old.retain(|&k| k < from);
            old.extend(new.into_iter().filter(|&k| k >= from && k != usize::MAX));
        }
        map(&mut self.violations, new.violations, from);
        map(&mut self.body, new.body, from);
        set(&mut self.endless, new.endless, from);
        map(&mut self.owner, new.owner, from);
        map(&mut self.forwarding, new.forwarding, from);
        map(&mut self.const_writes, new.const_writes, from);
        map(&mut self.endless_const_writes, new.endless_const_writes, from);
        set(&mut self.do_block, new.do_block, from);
        set(&mut self.brace_arg, new.brace_arg, from);
        set(&mut self.term_headers, new.term_headers, from);
        map(&mut self.cmd_args, new.cmd_args, from);
        self.heredocs.retain(|h| h.0 < from);
        self.heredocs.extend(new.heredocs.into_iter().filter(|h| h.0 >= from && h.0 != usize::MAX));
    }

    /// The first token after the one ending at `end`, skipping newlines (ignored after an operator by
    /// the older lexers).
    /// Below 3.3 a `block_command` is no call argument: as the only argument in `(...)` or `[...]`
    /// of a call, `super` or `yield`, or the only subscript of an index assignment or op-assign, the
    /// grammar fails at its `do` (`foo(bar baz do end)`, `a[bar baz do end] = 1`; #239, #302, #370).
    fn sole_block_command(&mut self, args: Option<ruby_prism::ArgumentsNode>) {
        if let Some(args) = args
            && args.arguments().len() == 1
            && let Some(d) = args.arguments().iter().next().and_then(|a| block_command_do(&a))
        {
            self.violation(d, 3.3);
        }
    }

    fn next_token(&self, end: usize) -> usize {
        let i = self.toks.partition_point(|t| t.start < end);
        self.toks[i..].iter().find(|t| !matches!(t.name, "tNL" | "tLABEL_NL")).map_or(usize::MAX, |t| t.start)
    }
    /// End of the first newline or `;` at or after `offset` (where a header without `then`/`do`/parens ends).
    fn term_after(&self, offset: usize) -> usize {
        let i = self.toks.partition_point(|t| t.start < offset);
        self.toks[i..].iter().find(|t| matches!(t.name, "tNL" | "tSEMI")).map_or(usize::MAX, |t| t.end)
    }
    fn violation(&mut self, offset: usize, below: f64) {
        if self.target < below {
            let ctx = self.ctx.last().copied().unwrap_or(offset);
            self.violations.entry(offset).or_insert(ctx);
        }
    }
    fn token_at(&self, offset: usize) -> Option<&Tok> {
        self.toks.get(self.toks.partition_point(|t| t.start < offset)).filter(|t| t.start == offset)
    }
    /// Builders::Default#check_condition: a multiple assignment as a condition is an error up to
    /// Ruby 2.3 (`if (a, b = foo)`), also inside `and`/`or`/`!`/parentheses/flip-flops.
    fn check_condition(&mut self, cond: &Node) {
        if let Some(m) = cond.as_multi_write_node() {
            if self.target < 2.4 {
                let l = m.location();
                let msg = "multiple assignment in conditional context".to_string();
                self.semantic.push((l.start_offset(), l.end_offset(), msg));
            }
        } else if let Some(b) = cond.as_parentheses_node().and_then(|p| p.body()) {
            self.check_condition(&b);
        } else if let Some(b) = cond.as_statements_node() {
            let body = b.body();
            if body.len() == 1 {
                self.check_condition(&body.iter().next().unwrap());
            }
        } else if let Some(a) = cond.as_and_node() {
            self.check_condition(&a.left());
            self.check_condition(&a.right());
        } else if let Some(o) = cond.as_or_node() {
            self.check_condition(&o.left());
            self.check_condition(&o.right());
        } else if let Some(r) = cond.as_range_node() {
            for side in [r.left(), r.right()].into_iter().flatten() {
                self.check_condition(&side);
            }
        } else if let Some(r) = cond.as_call_node().filter(|c| c.name().as_slice() == b"!").and_then(|c| c.receiver()) {
            self.check_condition(&r);
        }
    }
    /// An `if`/`elsif`/`unless` keyword's condition is an `expr_value`: a statement that is no
    /// `expr` there (`if a if b`, Prism's `if (a if b)`) fails below 3.3 (#643). `kw` after the
    /// condition is a modifier.
    fn keyword_condition(&mut self, kw: usize, cond: &Node) {
        if kw < cond.location().start_offset()
            && let Some(at) = self.stmt_only(cond)
        {
            self.violation(at, 3.3);
        }
    }
    /// Where ruby23.y's `stmt` rules that are no `expr` fail when an `expr` is expected (`foo (...)`,
    /// #488): a modifier's keyword (after its own statement's), `alias`/`undef`/`END`, a command
    /// assignment's first argument, a multiple assignment's or `lhs = mrhs`'s first `,` or `*`.
    fn stmt_only<'a>(&self, x: &Node<'a>) -> Option<usize> {
        let first_stmt = |s: Option<ruby_prism::StatementsNode<'a>>| s.and_then(|s| s.body().iter().next());
        let modifier = |kw: ruby_prism::Location, stmt: Option<Node>| {
            let kw = kw.start_offset();
            (kw > x.location().start_offset()).then(|| stmt.and_then(|s| self.stmt_only(&s)).unwrap_or(kw))
        };
        // The `,` after a list's first item, or the item when it is a splat.
        let list = |first: Option<Node>| {
            let first = first?;
            if first.as_splat_node().is_some() {
                return Some(first.location().start_offset());
            }
            self.toks.get(self.toks.partition_point(|t| t.start < first.location().end_offset())).map(|t| t.start)
        };
        if let Some(n) = x.as_if_node() {
            return modifier(n.if_keyword_loc()?, first_stmt(n.statements()));
        }
        if let Some(n) = x.as_unless_node() {
            return modifier(n.unless_keyword_loc(), first_stmt(n.statements()));
        }
        if let Some(n) = x.as_while_node() {
            return modifier(n.while_keyword_loc(), first_stmt(n.statements()));
        }
        if let Some(n) = x.as_until_node() {
            return modifier(n.until_keyword_loc(), first_stmt(n.statements()));
        }
        if let Some(n) = x.as_rescue_modifier_node() {
            return modifier(n.keyword_loc(), Some(n.expression()));
        }
        if x.as_alias_method_node().is_some()
            || x.as_alias_global_variable_node().is_some()
            || x.as_undef_node().is_some()
            || x.as_post_execution_node().is_some()
        {
            return Some(x.location().start_offset());
        }
        if let Some(m) = x.as_multi_write_node() {
            return list(m.lefts().iter().next().or_else(|| m.rest()));
        }
        if let Some(at) = command_asgn_arg(x) {
            return Some(at);
        }
        let value = crate::ast::assignment_parts(x).map(|(_, v)| v).or_else(|| setter_value(x))?;
        let mrhs = value.as_array_node().filter(|a| a.opening_loc().is_none())?;
        list(mrhs.elements().iter().next())
    }
    fn in_ctx(&mut self, start: usize, f: impl FnOnce(&mut Self)) {
        self.ctx.push(start);
        f(self);
        self.ctx.pop();
    }
    fn mid(&mut self, kw: usize) {
        if let Some(&o) = self.owners.last() {
            self.owner.insert(kw, o);
        }
    }
    fn begin_clauses(&mut self, n: &ruby_prism::BeginNode) {
        let mut rescue = n.rescue_clause();
        while let Some(r) = rescue {
            self.mid(r.keyword_loc().start_offset());
            if let Some(t) = r.then_keyword_loc() {
                self.mid(t.start_offset());
            }
            rescue = r.subsequent();
        }
        if let Some(e) = n.else_clause() {
            self.mid(e.else_keyword_loc().start_offset());
        }
        if let Some(e) = n.ensure_clause() {
            self.mid(e.ensure_keyword_loc().start_offset());
        }
    }
    fn with_owner(&mut self, opener: usize, body: usize, f: impl FnOnce(&mut Self)) {
        self.body.insert(opener, body);
        self.owners.push(opener);
        f(self);
        self.owners.pop();
    }
}

impl<'pr> Visit<'pr> for Walk<'_> {
    // Below 2.4 (no `command_rhs` yet) an op-assign's value, or an op-assign that is an
    // assignment's value, cannot be a command assignment (`x = y ||= foo 1`, `x ||= y = foo 1`):
    // the grammar fails at the command's first argument (#339).
    fn visit_branch_node_enter(&mut self, node: Node<'pr>) {
        if self.target >= 2.4 || node.as_multi_write_node().is_some() {
            return;
        }
        let op_assign = |n: &Node| crate::ast::assignment_parts(n).is_some_and(|(op, _)| op.as_slice() != b"=");
        let value = match crate::ast::assignment_parts(&node) {
            Some((_, v)) => v,
            None => match setter_value(&node) {
                Some(v) => v,
                None => return,
            },
        };
        if (op_assign(&node) || op_assign(&value))
            && let Some(at) = command_asgn_arg(&value)
        {
            self.violation(at, 2.4);
        }
    }

    fn visit_def_node(&mut self, n: &ruby_prism::DefNode<'pr>) {
        let kw = n.def_keyword_loc().start_offset();
        self.ctx.push(kw);
        let params = n.parameters();
        if n.equal_loc().is_some() && self.target >= 3.0 {
            self.endless.insert(kw);
            let body = n.body().and_then(|b| b.as_statements_node()).and_then(|s| s.body().iter().next());
            if let Some((arg, block)) = body.as_ref().and_then(command_parts) {
                // 3.0 takes only an `arg` as the body: a command fails at its first argument. 3.1 and
                // 3.2 take a command, but not its `do` block.
                if self.target < 3.1 {
                    self.violation(arg, 3.1);
                } else if let Some(at) = block {
                    self.violation(at, 3.3);
                }
            }
        } else {
            // Below 3.0 an endless def fails at its `=`; with parentheses its body has begun there,
            // so recovery stays inside a def that then lacks its `end`.
            if let Some(eq) = n.equal_loc() {
                self.violation(eq.start_offset(), 3.0);
            }
            if n.lparen_loc().is_none() {
                self.term_headers.insert(kw);
            }
            let header_end = params.as_ref().map_or(n.name_loc().end_offset(), |p| p.location().end_offset());
            let body = n.rparen_loc().map_or_else(
                || if n.equal_loc().is_some() { usize::MAX } else { self.term_after(header_end) },
                |r| r.end_offset(),
            );
            self.body.insert(kw, body);
        }
        let forwarding =
            params.as_ref().and_then(|p| p.keyword_rest().filter(|k| k.as_forwarding_parameter_node().is_some()));
        if let (Some(p), Some(f)) = (&params, &forwarding) {
            let at = f.location().start_offset();
            // `...` alone from 2.7; after required parameters from 2.7 (parser gem); without
            // parentheses or after optional, rest or keyword parameters from 3.1.
            self.violation(at, 2.7);
            let unparenthesized = n.lparen_loc().is_none();
            if unparenthesized
                || p.optionals().iter().next().is_some()
                || p.rest().is_some()
                || p.keywords().iter().next().is_some()
            {
                self.violation(at, 3.1);
            }
        }
        self.defs.push((kw, forwarding.is_some()));
        self.owners.push(kw);
        if let Some(b) = n.body().and_then(|b| b.as_begin_node()) {
            self.begin_clauses(&b);
        }
        let in_def = std::mem::replace(&mut self.in_def, true);
        let in_endless = std::mem::replace(&mut self.in_endless, n.equal_loc().map(|_| kw));
        ruby_prism::visit_def_node(self, n);
        (self.in_def, self.in_endless) = (in_def, in_endless);
        self.owners.pop();
        self.defs.pop();
        self.ctx.pop();
    }

    fn visit_class_node(&mut self, n: &ruby_prism::ClassNode<'pr>) {
        let kw = n.class_keyword_loc().start_offset();
        let header = n.superclass().map_or(n.constant_path().location().end_offset(), |s| s.location().end_offset());
        let body = self.term_after(header);
        if n.superclass().is_some() {
            self.term_headers.insert(kw);
        }
        self.with_owner(kw, body, |s| {
            if let Some(b) = n.body().and_then(|b| b.as_begin_node()) {
                s.begin_clauses(&b);
            }
            ruby_prism::visit_class_node(s, n);
        });
    }

    fn visit_module_node(&mut self, n: &ruby_prism::ModuleNode<'pr>) {
        let kw = n.module_keyword_loc().start_offset();
        // `module A.B`, which Prism accepts: the grammar's name is a constant path.
        if n.constant_path().as_call_node().is_some() {
            let end = n.constant_path().location().end_offset();
            if let Some(t) = self.toks.iter().find(|t| t.start >= end) {
                self.violations.entry(t.start).or_insert(t.start);
            }
        }
        let body = self.term_after(n.constant_path().location().end_offset());
        self.with_owner(kw, body, |s| {
            if let Some(b) = n.body().and_then(|b| b.as_begin_node()) {
                s.begin_clauses(&b);
            }
            ruby_prism::visit_module_node(s, n);
        });
    }

    fn visit_singleton_class_node(&mut self, n: &ruby_prism::SingletonClassNode<'pr>) {
        let kw = n.class_keyword_loc().start_offset();
        let body = self.term_after(n.expression().location().end_offset());
        self.term_headers.insert(kw);
        self.with_owner(kw, body, |s| {
            if let Some(b) = n.body().and_then(|b| b.as_begin_node()) {
                s.begin_clauses(&b);
            }
            let in_def = std::mem::replace(&mut s.in_def, false);
            let in_endless = s.in_endless.take();
            ruby_prism::visit_singleton_class_node(s, n);
            (s.in_def, s.in_endless) = (in_def, in_endless);
        });
    }

    fn visit_if_node(&mut self, n: &ruby_prism::IfNode<'pr>) {
        self.check_condition(&n.predicate());
        if let Some(k) = n.if_keyword_loc() {
            self.keyword_condition(k.start_offset(), &n.predicate());
        }
        // Ternaries and modifiers have no `end`; an `elsif` belongs to the first `if`.
        let Some(kw) = n.if_keyword_loc().filter(|k| n.end_keyword_loc().is_some() && k.as_slice() == b"if") else {
            return ruby_prism::visit_if_node(self, n);
        };
        let kw = kw.start_offset();
        let body = n
            .then_keyword_loc()
            .map_or_else(|| self.term_after(n.predicate().location().end_offset()), |t| t.end_offset());
        self.body.insert(kw, body);
        self.term_headers.insert(kw);
        let mut cur = n.then_keyword_loc().map(|t| t.start_offset()).into_iter().collect::<Vec<_>>();
        let mut sub = n.subsequent();
        while let Some(s) = sub {
            if let Some(e) = s.as_else_node() {
                cur.push(e.else_keyword_loc().start_offset());
                sub = None;
            } else if let Some(i) = s.as_if_node() {
                cur.extend(i.if_keyword_loc().map(|l| l.start_offset()));
                cur.extend(i.then_keyword_loc().map(|l| l.start_offset()));
                sub = i.subsequent();
            } else {
                sub = None;
            }
        }
        for c in cur {
            self.owner.insert(c, kw);
        }
        ruby_prism::visit_if_node(self, n);
    }

    fn visit_unless_node(&mut self, n: &ruby_prism::UnlessNode<'pr>) {
        self.check_condition(&n.predicate());
        self.keyword_condition(n.unless_keyword_loc().start_offset(), &n.predicate());
        if n.end_keyword_loc().is_some() {
            let kw = n.unless_keyword_loc().start_offset();
            let body = n
                .then_keyword_loc()
                .map_or_else(|| self.term_after(n.predicate().location().end_offset()), |t| t.end_offset());
            self.body.insert(kw, body);
            self.term_headers.insert(kw);
            for c in n.then_keyword_loc().into_iter().chain(n.else_clause().map(|e| e.else_keyword_loc())) {
                self.owner.insert(c.start_offset(), kw);
            }
        }
        ruby_prism::visit_unless_node(self, n);
    }

    fn visit_while_node(&mut self, n: &ruby_prism::WhileNode<'pr>) {
        self.check_condition(&n.predicate());
        if n.end_keyword_loc().is_some() {
            let kw = n.while_keyword_loc().start_offset();
            let body = n
                .do_keyword_loc()
                .map_or_else(|| self.term_after(n.predicate().location().end_offset()), |d| d.end_offset());
            self.body.insert(kw, body);
            self.term_headers.insert(kw);
            if let Some(d) = n.do_keyword_loc() {
                self.owner.insert(d.start_offset(), kw);
            }
        }
        ruby_prism::visit_while_node(self, n);
    }

    fn visit_until_node(&mut self, n: &ruby_prism::UntilNode<'pr>) {
        self.check_condition(&n.predicate());
        if n.end_keyword_loc().is_some() {
            let kw = n.until_keyword_loc().start_offset();
            let body = n
                .do_keyword_loc()
                .map_or_else(|| self.term_after(n.predicate().location().end_offset()), |d| d.end_offset());
            self.body.insert(kw, body);
            self.term_headers.insert(kw);
            if let Some(d) = n.do_keyword_loc() {
                self.owner.insert(d.start_offset(), kw);
            }
        }
        ruby_prism::visit_until_node(self, n);
    }

    fn visit_for_node(&mut self, n: &ruby_prism::ForNode<'pr>) {
        let kw = n.for_keyword_loc().start_offset();
        let body = n
            .do_keyword_loc()
            .map_or_else(|| self.term_after(n.collection().location().end_offset()), |d| d.end_offset());
        self.body.insert(kw, body);
        self.term_headers.insert(kw);
        self.owner.insert(n.in_keyword_loc().start_offset(), kw);
        if let Some(d) = n.do_keyword_loc() {
            self.owner.insert(d.start_offset(), kw);
        }
        ruby_prism::visit_for_node(self, n);
    }

    fn visit_case_node(&mut self, n: &ruby_prism::CaseNode<'pr>) {
        let kw = n.case_keyword_loc().start_offset();
        let mut first = true;
        for c in n.conditions().iter() {
            let Some(w) = c.as_when_node() else { continue };
            self.owner.insert(w.when_keyword_loc().start_offset(), kw);
            if let Some(t) = w.then_keyword_loc() {
                self.owner.insert(t.start_offset(), kw);
            }
            if first {
                let last = w
                    .conditions()
                    .iter()
                    .last()
                    .map_or(w.when_keyword_loc().end_offset(), |c| c.location().end_offset());
                let body = w.then_keyword_loc().map_or_else(|| self.term_after(last), |t| t.end_offset());
                self.body.insert(kw, body);
                self.term_headers.insert(kw);
                first = false;
            }
        }
        if let Some(e) = n.else_clause() {
            self.owner.insert(e.else_keyword_loc().start_offset(), kw);
        }
        ruby_prism::visit_case_node(self, n);
    }

    fn visit_case_match_node(&mut self, n: &ruby_prism::CaseMatchNode<'pr>) {
        let kw = n.case_keyword_loc().start_offset();
        self.ctx.push(kw);
        let mut first = true;
        for c in n.conditions().iter() {
            let Some(i) = c.as_in_node() else { continue };
            self.owner.insert(i.in_keyword_loc().start_offset(), kw);
            if let Some(t) = i.then_keyword_loc() {
                self.owner.insert(t.start_offset(), kw);
            }
            if first {
                self.violation(i.in_keyword_loc().start_offset(), 2.7);
                let body = i
                    .then_keyword_loc()
                    .map_or_else(|| self.term_after(i.pattern().location().end_offset()), |t| t.end_offset());
                self.body.insert(kw, body);
                self.term_headers.insert(kw);
                first = false;
            }
        }
        if let Some(e) = n.else_clause() {
            self.owner.insert(e.else_keyword_loc().start_offset(), kw);
        }
        ruby_prism::visit_case_match_node(self, n);
        self.ctx.pop();
    }

    fn visit_begin_node(&mut self, n: &ruby_prism::BeginNode<'pr>) {
        if let Some(kw) = n.begin_keyword_loc() {
            let kw = kw.start_offset();
            self.with_owner(kw, n.begin_keyword_loc().map_or(kw, |l| l.end_offset()), |s| {
                s.begin_clauses(n);
                ruby_prism::visit_begin_node(s, n);
            });
        } else {
            ruby_prism::visit_begin_node(self, n);
        }
    }

    fn visit_block_node(&mut self, n: &ruby_prism::BlockNode<'pr>) {
        let open = n.opening_loc().start_offset();
        let body = n
            .parameters()
            .and_then(|p| p.as_block_parameters_node())
            .and_then(|p| p.closing_loc())
            .map_or(n.opening_loc().end_offset(), |c| c.end_offset());
        let body_node = n.body().and_then(|b| b.as_begin_node());
        self.ctx.push(open);
        // `rescue`/`ensure` in a do...end block: 2.5.
        if let Some(b) = &body_node {
            if let Some(r) = b.rescue_clause() {
                self.violation(r.keyword_loc().start_offset(), 2.5);
            } else if let Some(e) = b.ensure_clause() {
                self.violation(e.ensure_keyword_loc().start_offset(), 2.5);
            }
        }
        self.with_owner(open, body, |s| {
            if let Some(b) = &body_node {
                s.begin_clauses(b);
            }
            ruby_prism::visit_block_node(s, n);
        });
        self.ctx.pop();
    }

    fn visit_lambda_node(&mut self, n: &ruby_prism::LambdaNode<'pr>) {
        let open = n.opening_loc().start_offset();
        let body_node = n.body().and_then(|b| b.as_begin_node());
        self.ctx.push(n.location().start_offset());
        // `rescue`/`ensure` in a `-> do ... end` body: 2.6 (`lambda_body`'s do_body).
        if n.opening_loc().as_slice() == b"do"
            && let Some(b) = &body_node
        {
            if let Some(r) = b.rescue_clause() {
                self.violation(r.keyword_loc().start_offset(), 2.6);
            } else if let Some(e) = b.ensure_clause() {
                self.violation(e.ensure_keyword_loc().start_offset(), 2.6);
            }
        }
        self.with_owner(open, n.opening_loc().end_offset(), |s| {
            if let Some(b) = &body_node {
                s.begin_clauses(b);
            }
            ruby_prism::visit_lambda_node(s, n);
        });
        self.ctx.pop();
    }

    fn visit_or_node(&mut self, n: &ruby_prism::OrNode<'pr>) {
        if n.operator_loc().as_slice() == b"or" && command_asgn(&n.left()) {
            self.violation(n.operator_loc().start_offset(), 3.3);
        }
        ruby_prism::visit_or_node(self, n);
    }

    fn visit_and_node(&mut self, n: &ruby_prism::AndNode<'pr>) {
        if n.operator_loc().as_slice() == b"and" && command_asgn(&n.left()) {
            self.violation(n.operator_loc().start_offset(), 3.3);
        }
        ruby_prism::visit_and_node(self, n);
    }

    fn visit_call_node(&mut self, n: &ruby_prism::CallNode<'pr>) {
        // The `do` of a command call's block (`foo a do`) lexes as kDO_BLOCK.
        if n.opening_loc().is_none()
            && n.arguments().is_some()
            && let Some(b) = n.block().and_then(|b| b.as_block_node()).filter(|b| b.opening_loc().as_slice() == b"do")
        {
            self.do_block.insert(b.opening_loc().start_offset());
        }
        if n.opening_loc().is_some() {
            self.sole_block_command(n.arguments());
        }
        // `foo[k] = v`: the subscript (`opt_call_args`) is every argument but the value (#370).
        if n.name().as_slice() == b"[]="
            && n.opening_loc().is_some_and(|o| o.as_slice() == b"[")
            && let Some(args) = n.arguments()
            && args.arguments().len() == 2
            && let Some(d) = args.arguments().iter().next().and_then(|a| block_command_do(&a))
        {
            self.violation(d, 3.3);
        }
        // Below 3.3 `not x` without parentheses is an expr, never an assigned value (`x = not y`;
        // #240); as an argument, see visit_arguments_node.
        if self.target < 3.3
            && let Some(m) = bare_not(n)
        {
            let i = self.toks.partition_point(|t| t.start < m.start_offset());
            // ...nor the operand of `!`, which takes an `arg` (`!not x`; #305).
            if i > 0 && matches!(self.toks[i - 1].name, "tEQL" | "tOP_ASGN" | "tBANG") {
                let next = self.next_token(m.end_offset());
                self.violation(next, 3.3);
            }
        }
        // A block on an index call (`a[k] { }`, `a[k] do end`): 2.5. Its `do` is a kDO_BLOCK.
        if n.name().as_slice() == b"[]"
            && n.opening_loc().is_some_and(|o| o.as_slice() == b"[")
            && let Some(b) = n.block().and_then(|b| b.as_block_node())
        {
            let open = b.opening_loc().start_offset();
            if self.target < 2.5 {
                if b.opening_loc().as_slice() == b"do" {
                    self.do_block.insert(open);
                } else {
                    self.brace_arg.insert(open);
                }
            }
            self.violation(open, 2.5);
        }
        // `command_args` (the parser pushes cmdarg around them): a call without parentheses
        // that is not an operator or attribute assignment.
        let name = String::from_utf8_lossy(n.name().as_slice());
        if n.opening_loc().is_none()
            && n.message_loc().is_some()
            && !crate::helpers::node_types::is_operator_method(&name)
            && !name.ends_with('=')
        {
            let block_arg = n.block().filter(|b| b.as_block_argument_node().is_some());
            self.command_args(n.arguments(), block_arg);
        }
        let start = n.message_loc().map_or(n.location().start_offset(), |m| m.start_offset());
        self.in_ctx(start, |s| ruby_prism::visit_call_node(s, n));
    }

    // An index op-assign or assignment target's subscript is `opt_call_args` too (#370).
    fn visit_index_operator_write_node(&mut self, n: &ruby_prism::IndexOperatorWriteNode<'pr>) {
        self.sole_block_command(n.arguments());
        ruby_prism::visit_index_operator_write_node(self, n);
    }

    fn visit_index_or_write_node(&mut self, n: &ruby_prism::IndexOrWriteNode<'pr>) {
        self.sole_block_command(n.arguments());
        ruby_prism::visit_index_or_write_node(self, n);
    }

    fn visit_index_and_write_node(&mut self, n: &ruby_prism::IndexAndWriteNode<'pr>) {
        self.sole_block_command(n.arguments());
        ruby_prism::visit_index_and_write_node(self, n);
    }

    fn visit_index_target_node(&mut self, n: &ruby_prism::IndexTargetNode<'pr>) {
        self.sole_block_command(n.arguments());
        ruby_prism::visit_index_target_node(self, n);
    }

    fn visit_super_node(&mut self, n: &ruby_prism::SuperNode<'pr>) {
        if n.lparen_loc().is_some() {
            self.sole_block_command(n.arguments());
        } else {
            self.command_args(n.arguments(), n.block().filter(|b| b.as_block_argument_node().is_some()));
            // As a command call's `do`.
            if let Some(b) = n.block().and_then(|b| b.as_block_node()).filter(|b| b.opening_loc().as_slice() == b"do") {
                self.do_block.insert(b.opening_loc().start_offset());
            }
        }
        self.in_ctx(n.keyword_loc().start_offset(), |s| ruby_prism::visit_super_node(s, n));
    }

    fn visit_yield_node(&mut self, n: &ruby_prism::YieldNode<'pr>) {
        if n.lparen_loc().is_some() {
            self.sole_block_command(n.arguments());
        } else {
            self.command_args(n.arguments(), None);
        }
        self.in_ctx(n.keyword_loc().start_offset(), |s| ruby_prism::visit_yield_node(s, n));
    }

    fn visit_string_node(&mut self, n: &ruby_prism::StringNode<'pr>) {
        self.heredoc(n.opening_loc(), Some(n.content_loc().start_offset()), n.closing_loc());
    }

    fn visit_x_string_node(&mut self, n: &ruby_prism::XStringNode<'pr>) {
        self.heredoc(Some(n.opening_loc()), Some(n.content_loc().start_offset()), Some(n.closing_loc()));
    }

    fn visit_interpolated_string_node(&mut self, n: &ruby_prism::InterpolatedStringNode<'pr>) {
        let body = n.parts().iter().next().map(|p| p.location().start_offset());
        self.heredoc(n.opening_loc(), body, n.closing_loc());
        ruby_prism::visit_interpolated_string_node(self, n);
    }

    fn visit_interpolated_x_string_node(&mut self, n: &ruby_prism::InterpolatedXStringNode<'pr>) {
        let body = n.parts().iter().next().map(|p| p.location().start_offset());
        self.heredoc(Some(n.opening_loc()), body, Some(n.closing_loc()));
        ruby_prism::visit_interpolated_x_string_node(self, n);
    }

    fn visit_parentheses_node(&mut self, n: &ruby_prism::ParenthesesNode<'pr>) {
        // `tLPAREN_ARG stmt rparen` has no `error` rule inside: recovery from an error in it pops it.
        let arg = self.token_at(n.opening_loc().start_offset()).is_some_and(|t| t.name == "tLPAREN_ARG");
        if !arg {
            self.body.insert(n.opening_loc().start_offset(), n.opening_loc().end_offset());
        }
        // Visited first, for the heredocs in it.
        ruby_prism::visit_parentheses_node(self, n);
        // `tLPAREN_ARG stmt rparen` (`expr` up to 2.3, #140, #488): one statement, newlines
        // around it (`rparen: opt_nl tRPAREN`; the lexer skips those after the paren).
        if arg
            && let Some(body) = n.body().and_then(|b| b.as_statements_node()).map(|b| b.body())
            && let Some(first) = body.iter().next()
        {
            // A `;` before or after the statement, or a second statement after a newline.
            let open = self.toks.partition_point(|t| t.start < n.opening_loc().end_offset());
            let lead = self.toks[open..].iter().find(|t| t.name != "tNL").filter(|t| t.name == "tSEMI");
            // The lexer goes on after the body of a heredoc the statement opens (lexed at its newline).
            let end = first.location().end_offset();
            let open = n.opening_loc().start_offset();
            let resume = self.heredocs.iter().filter(|h| h.0 > open && h.0 < end).map(|h| h.1.1).max();
            let at = lead
                .map(|t| t.start)
                // A second tNL Prism ignores (no token) fails at the token after it.
                .or_else(|| {
                    let at = paren_arg_term(self.text, end, resume, self.target)?;
                    self.toks.get(self.toks.partition_point(|t| t.start < at)).map(|t| t.start)
                })
                .or_else(|| body.iter().nth(1).map(|s| s.location().start_offset()));
            if let Some(at) = at {
                self.violation(at, 3.3);
            }
            if let Some(at) = self.stmt_only(&first) {
                self.violation(at, 2.4);
            }
        }
    }

    fn visit_embedded_statements_node(&mut self, n: &ruby_prism::EmbeddedStatementsNode<'pr>) {
        self.body.insert(n.opening_loc().start_offset(), n.opening_loc().end_offset());
        ruby_prism::visit_embedded_statements_node(self, n);
    }

    fn visit_pre_execution_node(&mut self, n: &ruby_prism::PreExecutionNode<'pr>) {
        self.body.insert(n.opening_loc().start_offset(), n.opening_loc().end_offset());
        ruby_prism::visit_pre_execution_node(self, n);
    }

    fn visit_post_execution_node(&mut self, n: &ruby_prism::PostExecutionNode<'pr>) {
        self.body.insert(n.opening_loc().start_offset(), n.opening_loc().end_offset());
        ruby_prism::visit_post_execution_node(self, n);
    }

    fn visit_arguments_node(&mut self, n: &ruby_prism::ArgumentsNode<'pr>) {
        for a in n.arguments().iter() {
            // Below 3.3 call arguments are `arg`s: `not x` without parentheses is an `expr`, so
            // the grammar fails on the token after `not` (#240).
            if let Some(m) = a.as_call_node().and_then(|c| bare_not(&c)) {
                let next = self.next_token(m.end_offset());
                self.violation(next, 3.3);
            }
            if let Some(s) = a.as_splat_node().filter(|s| s.expression().is_none()) {
                let next = self.next_token(s.operator_loc().end_offset());
                self.violation(next, 3.2);
            } else if let Some(f) = a.as_forwarding_arguments_node() {
                let at = f.location().start_offset();
                self.violation(at, 2.7);
                // A trailing comma after `...` is 3.3+ (`c(a, ...,)`).
                let next = self.next_token(f.location().end_offset());
                if self.token_at(next).is_some_and(|t| t.name == "tCOMMA") {
                    self.violation(next, 3.3);
                }
                if let Some(&(kw, _)) = self.defs.iter().rev().find(|d| d.1) {
                    self.forwarding.insert(at, kw);
                }
            }
        }
        ruby_prism::visit_arguments_node(self, n);
    }

    fn visit_array_node(&mut self, n: &ruby_prism::ArrayNode<'pr>) {
        self.in_ctx(n.location().start_offset(), |s| {
            for a in n.elements().iter() {
                if let Some(splat) = a.as_splat_node().filter(|x| x.expression().is_none()) {
                    let next = s.next_token(splat.operator_loc().end_offset());
                    s.violation(next, 3.2);
                }
            }
            ruby_prism::visit_array_node(s, n);
        });
    }

    fn visit_hash_node(&mut self, n: &ruby_prism::HashNode<'pr>) {
        self.in_ctx(n.location().start_offset(), |s| {
            for e in n.elements().iter() {
                s.hash_element(&e);
            }
            ruby_prism::visit_hash_node(s, n);
        });
    }

    fn visit_keyword_hash_node(&mut self, n: &ruby_prism::KeywordHashNode<'pr>) {
        for e in n.elements().iter() {
            self.hash_element(&e);
        }
        ruby_prism::visit_keyword_hash_node(self, n);
    }

    fn visit_block_argument_node(&mut self, n: &ruby_prism::BlockArgumentNode<'pr>) {
        if n.expression().is_none() {
            let next = self.next_token(n.operator_loc().end_offset());
            self.violation(next, 3.1);
        }
        ruby_prism::visit_block_argument_node(self, n);
    }

    fn visit_block_parameter_node(&mut self, n: &ruby_prism::BlockParameterNode<'pr>) {
        if n.name().is_none() {
            let next = self.next_token(n.operator_loc().end_offset());
            self.violation(next, 3.1);
        }
    }

    fn visit_no_keywords_parameter_node(&mut self, n: &ruby_prism::NoKeywordsParameterNode<'pr>) {
        self.violation(n.keyword_loc().start_offset(), 2.7);
    }

    fn visit_match_required_node(&mut self, n: &ruby_prism::MatchRequiredNode<'pr>) {
        self.in_ctx(n.location().start_offset(), |s| {
            s.violation(n.operator_loc().start_offset(), 3.0);
            ruby_prism::visit_match_required_node(s, n);
        });
    }

    fn visit_match_predicate_node(&mut self, n: &ruby_prism::MatchPredicateNode<'pr>) {
        // Below 3.3 the value of `value in pat` is an `arg`: a command whose arguments run up to the
        // `in` (`return x in [1]`, which Prism reads as `(return x) in [1]`) fails there (#231), and
        // so does an assignment of one (`x = foo 1 in [1]`, a command_asgn; #304).
        let v = n.value();
        let command = v.as_return_node().is_some_and(|r| r.arguments().is_some())
            || v.as_break_node().is_some_and(|r| r.arguments().is_some())
            || v.as_next_node().is_some_and(|r| r.arguments().is_some())
            || v.as_yield_node().is_some_and(|y| y.arguments().is_some() && y.lparen_loc().is_none())
            || v.as_super_node().is_some_and(|y| y.arguments().is_some() && y.lparen_loc().is_none());
        if command || command_asgn(&v) {
            self.violation(n.keyword_loc().start_offset(), 3.3);
        }
        self.in_ctx(n.location().start_offset(), |s| {
            s.violation(n.keyword_loc().start_offset(), 2.7);
            ruby_prism::visit_match_predicate_node(s, n);
        });
    }

    fn visit_find_pattern_node(&mut self, n: &ruby_prism::FindPatternNode<'pr>) {
        self.violation(n.right().location().start_offset(), 3.0);
        ruby_prism::visit_find_pattern_node(self, n);
    }

    fn visit_pinned_expression_node(&mut self, n: &ruby_prism::PinnedExpressionNode<'pr>) {
        self.violation(n.lparen_loc().start_offset(), 3.1);
        ruby_prism::visit_pinned_expression_node(self, n);
    }

    fn visit_pinned_variable_node(&mut self, n: &ruby_prism::PinnedVariableNode<'pr>) {
        if n.variable().as_local_variable_read_node().is_none() {
            self.violation(n.variable().location().start_offset(), 3.1);
        }
        ruby_prism::visit_pinned_variable_node(self, n);
    }

    fn visit_constant_write_node(&mut self, n: &ruby_prism::ConstantWriteNode<'pr>) {
        self.const_write(&n.name_loc(), &n.operator_loc());
        ruby_prism::visit_constant_write_node(self, n);
    }

    fn visit_constant_or_write_node(&mut self, n: &ruby_prism::ConstantOrWriteNode<'pr>) {
        self.const_write(&n.name_loc(), &n.operator_loc());
        self.dynamic_const |= self.in_def;
        ruby_prism::visit_constant_or_write_node(self, n);
    }

    fn visit_constant_and_write_node(&mut self, n: &ruby_prism::ConstantAndWriteNode<'pr>) {
        self.const_write(&n.name_loc(), &n.operator_loc());
        self.dynamic_const |= self.in_def;
        ruby_prism::visit_constant_and_write_node(self, n);
    }

    fn visit_constant_operator_write_node(&mut self, n: &ruby_prism::ConstantOperatorWriteNode<'pr>) {
        self.const_write(&n.name_loc(), &n.binary_operator_loc());
        self.dynamic_const |= self.in_def;
        ruby_prism::visit_constant_operator_write_node(self, n);
    }

    fn visit_constant_path_write_node(&mut self, n: &ruby_prism::ConstantPathWriteNode<'pr>) {
        self.const_write(&n.target().location(), &n.operator_loc());
        ruby_prism::visit_constant_path_write_node(self, n);
    }

    fn visit_constant_path_or_write_node(&mut self, n: &ruby_prism::ConstantPathOrWriteNode<'pr>) {
        ruby_prism::visit_constant_path_or_write_node(self, n);
    }

    fn visit_constant_path_and_write_node(&mut self, n: &ruby_prism::ConstantPathAndWriteNode<'pr>) {
        ruby_prism::visit_constant_path_and_write_node(self, n);
    }

    fn visit_constant_path_operator_write_node(&mut self, n: &ruby_prism::ConstantPathOperatorWriteNode<'pr>) {
        ruby_prism::visit_constant_path_operator_write_node(self, n);
    }

    fn visit_range_node(&mut self, n: &ruby_prism::RangeNode<'pr>) {
        self.in_ctx(n.location().start_offset(), |s| {
            if n.left().is_none() {
                s.violation(n.operator_loc().start_offset(), 2.7);
            }
            if n.right().is_none() {
                let next = s.next_token(n.operator_loc().end_offset());
                s.violation(next, 2.6);
            }
            ruby_prism::visit_range_node(s, n);
            // With endless ranges and no beginless ones (2.6), `0.. ..3` is `(0..)..3`, where
            // Prism reads `0..(..3)`.
            if s.target >= 2.6
                && let Some(r) = n.right().and_then(|r| r.as_range_node())
                && r.left().is_none()
            {
                s.violations.remove(&r.operator_loc().start_offset());
            }
        });
    }
}

impl Walk<'_> {
    /// `body`: where the first part starts (the body's first line), if any.
    fn heredoc(
        &mut self,
        open: Option<ruby_prism::Location>,
        body: Option<usize>,
        close: Option<ruby_prism::Location>,
    ) {
        if let (Some(o), Some(c)) = (open, close)
            && o.as_slice().starts_with(b"<<")
        {
            let start = body.unwrap_or(c.start_offset()).min(c.start_offset());
            self.heredocs.push((o.start_offset(), (start, c.end_offset())));
        }
    }

    fn command_args(&mut self, args: Option<ruby_prism::ArgumentsNode>, block_arg: Option<Node>) {
        let mut range = args.map(|a| (a.location().start_offset(), a.location().end_offset()));
        if let Some(b) = block_arg {
            let (s, e) = (b.location().start_offset(), b.location().end_offset());
            range = Some(range.map_or((s, e), |(rs, re)| (rs.min(s), re.max(e))));
        }
        if let Some((s, e)) = range {
            self.cmd_args.insert(s, e);
        }
    }

    fn const_write(&mut self, target: &ruby_prism::Location, op: &ruby_prism::Location) {
        self.const_writes.insert(op.start_offset(), (target.start_offset(), target.end_offset()));
        if let Some(kw) = self.in_endless {
            self.endless_const_writes.insert(op.start_offset(), kw);
        }
    }

    fn hash_element(&mut self, e: &Node) {
        if let Some(s) = e.as_assoc_splat_node().filter(|s| s.value().is_none()) {
            let next = self.next_token(s.operator_loc().end_offset());
            self.violation(next, 3.2);
        } else if let Some(a) = e.as_assoc_node().filter(|a| a.value().as_implicit_node().is_some()) {
            let next = self.next_token(a.key().location().end_offset());
            self.violation(next, 3.1);
        }
    }
}

/// A chain of calls or variables (`a`, `a.b`, `A::B`, `a&.b(1)[2]`): what a multiple-assignment
/// item can be (only its tokens outside brackets are given).
/// `command_asgn`: an assignment whose value is a command call without parentheses (`a = foo 1`,
/// `a.b += foo 1`, `a = b = foo 1`). Below 3.3 it is a statement, so it cannot be the left operand
/// of `or`/`and`.
/// The `not` of a `not x` without parentheses (an `expr` below 3.3): not a method named `not`
/// after `.`/`&.`/`::` (`foo(a.not)`, #369), and not `not()` (`kNOT tLPAREN2 rparen`, a primary).
fn bare_not<'pr>(c: &ruby_prism::CallNode<'pr>) -> Option<ruby_prism::Location<'pr>> {
    let m = c.message_loc().filter(|m| m.as_slice() == b"not")?;
    let empty_parens = c
        .receiver()
        .and_then(|r| r.as_parentheses_node())
        .is_some_and(|p| p.body().is_none() && p.opening_loc().start_offset() == m.end_offset());
    (c.opening_loc().is_none() && c.call_operator_loc().is_none() && !empty_parens).then_some(m)
}

/// The `do` of a `block_command`: a command with a `do` block (`bar baz do end`, `super x do end`)
/// or a call chained on one (`bar baz do end.qux`).
fn block_command_do(n: &Node) -> Option<usize> {
    let do_of = |b: Option<Node>| {
        let b = b?.as_block_node().filter(|b| b.opening_loc().as_slice() == b"do")?;
        Some(b.opening_loc().start_offset())
    };
    if let Some(c) = n.as_call_node() {
        if c.opening_loc().is_none()
            && c.arguments().is_some()
            && let Some(d) = do_of(c.block())
        {
            return Some(d);
        }
        return block_command_do(&c.receiver()?);
    }
    let s = n.as_super_node().filter(|s| s.lparen_loc().is_none() && s.arguments().is_some())?;
    do_of(s.block())
}

fn command_asgn(node: &Node) -> bool {
    command_asgn_arg(node).is_some()
}

/// The value of a setter call (`a.b = v`, `a[i] = v`).
fn setter_value<'pr>(node: &Node<'pr>) -> Option<Node<'pr>> {
    let setter = node.as_call_node().filter(|c| c.equal_loc().is_some())?;
    setter.arguments()?.arguments().last()
}

/// The first argument of `node` when it is a command (a call, `super`, `yield`, `return`, `break` or
/// `next` whose arguments have no parentheses; also before a modifier `rescue`, or before a call on
/// its `do` block), and that block's start.
fn command_parts(node: &Node) -> Option<(usize, Option<usize>)> {
    if let Some(r) = node.as_rescue_modifier_node() {
        return command_parts(&r.expression());
    }
    let (args, block) = if let Some(c) = node.as_call_node() {
        // `puts x do ... end.foo`
        if let Some(parts) = c.receiver().and_then(|r| command_parts(&r)).filter(|p| p.1.is_some()) {
            return Some(parts);
        }
        let name = String::from_utf8_lossy(c.name().as_slice());
        if c.opening_loc().is_some() || crate::helpers::node_types::is_operator_method(&name) || name.ends_with('=') {
            return None;
        }
        (c.arguments(), c.block())
    } else if let Some(s) = node.as_super_node() {
        (s.arguments().filter(|_| s.lparen_loc().is_none()), s.block())
    } else if let Some(y) = node.as_yield_node() {
        (y.arguments().filter(|_| y.lparen_loc().is_none()), None)
    } else {
        let args = (node.as_return_node().map(|n| n.arguments()))
            .or_else(|| node.as_break_node().map(|n| n.arguments()))
            .or_else(|| node.as_next_node().map(|n| n.arguments()))??;
        let first = args.arguments().iter().next()?;
        // `return foo x do ... end`
        return Some((first.location().start_offset(), command_parts(&first).and_then(|p| p.1)));
    };
    let first = args?.arguments().iter().next()?.location().start_offset();
    let block = block.and_then(|b| b.as_block_node()).map(|b| b.opening_loc()).filter(|o| o.as_slice() == b"do");
    Some((first, block.map(|o| o.start_offset())))
}

/// `command_asgn`'s command (a call, `super`, `yield`, `return`, `break`, `next` with arguments
/// and no parentheses, also before a `rescue` modifier): the start of its first argument.
fn command_asgn_arg(node: &Node) -> Option<usize> {
    let value = match crate::ast::assignment_parts(node) {
        Some((_, v)) if node.as_multi_write_node().is_none() => v,
        _ => setter_value(node)?,
    };
    let value = value.as_rescue_modifier_node().map_or(value, |r| r.expression());
    if let Some(at) = command_asgn_arg(&value) {
        return Some(at);
    }
    let first =
        |a: Option<ruby_prism::ArgumentsNode>| a?.arguments().iter().next().map(|v| v.location().start_offset());
    if let Some(c) = value.as_call_node() {
        let name = String::from_utf8_lossy(c.name().as_slice());
        let command = c.opening_loc().is_none()
            && c.message_loc().is_some()
            && !crate::helpers::node_types::is_operator_method(&name)
            && !name.ends_with('=');
        return first(c.arguments()).filter(|_| command);
    }
    if let Some(s) = value.as_super_node() {
        return first(s.arguments()).filter(|_| s.lparen_loc().is_none());
    }
    if let Some(y) = value.as_yield_node() {
        return first(y.arguments()).filter(|_| y.lparen_loc().is_none());
    }
    first(value.as_return_node().and_then(|r| r.arguments()))
        .or_else(|| first(value.as_break_node().and_then(|r| r.arguments())))
        .or_else(|| first(value.as_next_node().and_then(|r| r.arguments())))
}

fn is_chain(item: &[Tok]) -> bool {
    let operand = |n: &str| matches!(n, "tIDENTIFIER" | "tFID" | "tCONSTANT" | "tIVAR" | "tGVAR" | "tCVAR" | "kSELF");
    // A literal receiver (`2.days.ago`) is a primary_value, but not an item on its own.
    let literal = |n: &str| {
        matches!(n, "tINTEGER" | "tFLOAT" | "tRATIONAL" | "tIMAGINARY" | "tSTRING" | "tSYMBOL" | "tCHARACTER")
    };
    let mut want_operand = true;
    let mut bare_literal = false;
    for (k, t) in item.iter().enumerate() {
        match (want_operand, t.name) {
            (true, n) if operand(n) => want_operand = false,
            (true, n) if k == 0 && literal(n) => (want_operand, bare_literal) = (false, true),
            (true, "tCOLON3") => {}
            (false, "tDOT" | "tANDDOT" | "tCOLON2") => (want_operand, bare_literal) = (true, false),
            (false, "tLPAREN2" | "tRPAREN" | "tLBRACK2" | "tRBRACK") => {}
            _ => return false,
        }
    }
    !want_operand && !bare_literal
}

/// The builder's error for a multiple-assignment item, if any.
fn mlhs_item_error(item: &[Tok], in_def: bool) -> Option<(usize, usize, &'static str)> {
    if let [t] = item
        && matches!(t.name, "kTRUE" | "kFALSE" | "kNIL" | "kSELF" | "k__FILE__" | "k__LINE__" | "k__ENCODING__")
    {
        return Some((t.start, t.end, "cannot assign to a keyword"));
    }
    // A constant target (`A`, `x::A`) while the parser believes it is in a def.
    if in_def
        && let [first, .., last] | [first @ last] = item
        && last.name == "tCONSTANT"
        && (item.len() == 1 || matches!(item[item.len() - 2].name, "tCOLON2" | "tCOLON3"))
        && is_chain(item)
    {
        return Some((first.start, last.end, "dynamic constant assignment"));
    }
    // The item's own call operator (`a&.b.c` is fine); a call with arguments is no item at all.
    if call_with_args(item) {
        return None;
    }
    let anddot = item
        .iter()
        .rev()
        .find(|t| matches!(t.name, "tDOT" | "tANDDOT" | "tCOLON2"))
        .filter(|t| t.name == "tANDDOT" && is_chain(item))?;
    Some((anddot.start, anddot.end, "&. inside multiple assignment destination"))
}

/// `a.b(1)`: a chain ending with parenthesized arguments, which cannot be assigned to.
fn call_with_args(item: &[Tok]) -> bool {
    item.last().is_some_and(|t| t.name == "tRPAREN") && is_chain(item)
}

struct Frame {
    name: &'static str,
    key: usize,
    closer: &'static str,
    body: Option<usize>,
    /// in_def when the construct opened (restored when a def or `class <<` closes).
    in_def: bool,
}

/// The marker `diagnostics` returns when racc gives up at `offset` (nothing is lexed after it):
/// an empty message, which callers drop.
fn gave_up(offset: usize) -> (usize, usize, String) {
    (offset, offset, String::new())
}

/// Runs racc's error recovery over the token stream (see the module doc). Returns the diagnostics
/// and where the first resumed parse that lexes the text differently from `toks` begins.
fn simulate(
    mut toks: Vec<Tok>,
    w: &Walk,
    text: &str,
    target: f64,
    seed: usize,
    actions: &[usize],
    circular: &[(usize, usize)],
) -> (Vec<(usize, usize, String)>, usize) {
    const MAX_REPARSES: usize = 256;
    let mut out = Vec::new();
    // A circular argument reference's yyerror leaves the parser's current argument set: later
    // reads of that name report it again (until another scope starts).
    let mut circular_arg: Option<&str> = None;
    // A builder error found here (circular reference, `return` in a class body) yyerrors when its
    // node reduces, with the next token as lookahead.
    let mut pending_yy: Option<usize> = None;
    let mut stack = vec![Frame { name: "", key: usize::MAX, closer: "$end", body: Some(0), in_def: false }];
    // racc's @racc_error_status: errors are reported only at 0; 3 = discarding tokens.
    let mut status = 0u8;
    let mut discarding = false;
    // Where parsing last resumed after an error, and where that parse fails next.
    let mut resume = 0;
    let mut fails_at = seed;
    // `return`s the current resumed parse finds directly in a class body.
    let mut bad_returns: Vec<usize> = Vec::new();
    let mut reparses = 0;
    let mut w = w.shifted(|o| o);
    let mut relexed = usize::MAX;
    // Where the parser gem's lexer stops, in tokens from a resumed parse.
    let mut lexer_error: Option<(usize, usize, String)> = None;
    // In an interpolation the lexer goes on inside the string, which a resumed parse knows only when
    // the parser still has it open: then the whole file's tokens are the closer ones.
    let interpolated = |read: &[Tok]| {
        let count = |name| read.iter().filter(|t| t.name == name).count();
        count("tSTRING_DBEG") > count("tSTRING_DEND")
    };
    let mut first_failure = |stack: &[Frame], w: &Walk, current: &[Tok]| {
        let from = current[0].start;
        reparses += 1;
        if reparses > MAX_REPARSES {
            return (usize::MAX, Vec::new(), None);
        }
        // Each open construct's header, made to parse on its own.
        let mut prefix = String::new();
        let mut frames = Vec::new();
        for f in &stack[1..] {
            let header = match (f.body, f.name) {
                (Some(b), _) => text.get(f.key..b).unwrap_or(""),
                // Brackets left open around a construct recovery stays in (`foo(bar do`).
                (None, "tLPAREN2" | "tLPAREN_ARG") => "_(",
                (None, "tLBRACK2") => "_[",
                (None, "tLBRACK") => "[",
                (None, "tLBRACE") => "{_:",
                _ => "",
            };
            let lead = match f.name {
                "kDO" | "tLCURLY" => "_ ",
                "tLAMBEG" | "kDO_LAMBDA" => "-> ",
                "tSTRING_DBEG" => "\"",
                _ => "",
            };
            frames.push((prefix.len() + lead.len(), f.key));
            prefix.push_str(&format!("{lead}{header}\n"));
        }
        // Clause keywords of popped constructs are judged by the simulation.
        let blank: Vec<(usize, usize)> =
            w.heredocs.iter().filter(|h| h.0 < from && h.1.0 >= from).map(|h| h.1).collect();
        let skip = |o| w.owner.contains_key(&o);
        let (first, returns, relexed) = first_error_after(text, &prefix, from, target, skip, &blank, current, &frames);
        (first.unwrap_or(usize::MAX), returns, relexed)
    };
    // A failure offset fails at the first token at or after it in source order, reached in lexer
    // order (a heredoc's body is lexed before the rest of its opening line).
    let index = |toks: &[Tok]| {
        let mut by_offset: Vec<(usize, usize)> = toks.iter().enumerate().map(|(i, t)| (t.start, i)).collect();
        by_offset.sort_unstable();
        by_offset
    };
    let mut by_offset = index(&toks);
    let fail_index = |by_offset: &[(usize, usize)], at: usize| {
        by_offset.get(by_offset.partition_point(|&(s, _)| s < at)).map_or(usize::MAX, |p| p.1)
    };
    // A semantic action's yyerror (racc's C core) cuts the reduced rule's states but searches for
    // an `error` shift from the stale current state, so it first pops one more: the state the
    // construct starting at `key` was parsed in. When that is the first state of the enclosing
    // body, the enclosing construct is lost too.
    let at_body_start = |toks: &[Tok], i: usize, w: &Walk, stack: &[Frame]| {
        let top = stack.last().unwrap();
        stack.len() > 1
            && i > 0
            && i != usize::MAX
            && w.term_headers.contains(&top.key)
            && top.body == Some(toks[i - 1].end)
    };
    // The last token shifted.
    let mut prev = "";
    let mut prev_end = 0;
    // The parser's @context.in_def.
    let mut in_def = false;
    let mut next_action = 0;
    // The current statement's frame depth, whether it can still be a multiple assignment, and the
    // tokens of its current item at that depth.
    let (mut stmt_depth, mut mlhs_ok, mut item) = (1, true, Vec::<Tok>::new());
    // The parser gem's cmdarg stack (top last): its lexer pushes false at each bracket and pops at
    // its closer; the parser pushes true around command arguments and false around block, def,
    // class, ... bodies, and pops when they reduce. Recovery skips the pops of what it discards,
    // so a `do` after an error inside command arguments lexes as kDO_BLOCK.
    let mut cmdarg = vec![false];
    // Open command arguments: (end offset, frame depth of the call's statement).
    let mut regions: Vec<(usize, usize)> = Vec::new();
    let opens_bracket = |n: &str| {
        matches!(n, "tLPAREN" | "tLPAREN2" | "tLPAREN_ARG" | "tLBRACK" | "tLBRACK2" | "tLBRACE" | "tLCURLY" | "tLAMBEG")
    };
    let action_frame = |n: &str| {
        matches!(
            n,
            "kDO"
                | "tLCURLY"
                | "kDEF"
                | "kCLASS"
                | "kSCLASS"
                | "kMODULE"
                | "kBEGIN"
                | "tLAMBEG"
                | "kDO_LAMBDA"
                | "tSTRING_DBEG"
        )
    };
    // The parser's @context.in_kwarg: set while a def's unparenthesized parameter list parses, and
    // left set when an error abandons it (a label ending its line then lexes a tNL).
    let mut in_kwarg = false;
    // Index of the last `,` that continued a multiple-assignment target list.
    let mut mlhs_comma: Option<usize> = None;
    let mut dangling_then = false;
    // Constructs whose `rescue` recovery discarded, and those with a useless `else` (2.6+).
    let mut lost_rescue: HashSet<usize> = HashSet::new();
    let mut useless_else: HashSet<usize> = HashSet::new();
    let mut next = 0;
    while let Some(&t) = toks.get(next) {
        let i = next;
        next += 1;
        if let Some((at, outer, msg)) = lexer_error.take_if(|e| t.start >= e.1) {
            out.retain(|d: &(usize, usize, String)| d.0 < outer);
            out.push((at, at + 1, msg));
            out.push(gave_up(at));
            break;
        }
        if t.name == "tLABEL_NL" && !in_kwarg {
            continue;
        }
        let kdo_block = t.name == "kDO" && !t.cmd_do && !w.do_block.contains(&t.start) && cmdarg.last() == Some(&true);
        if opens_bracket(t.name) {
            cmdarg.push(false);
        } else if matches!(t.name, "tRPAREN" | "tRBRACK" | "tRCURLY") {
            cmdarg.pop();
        }
        // Command arguments that ended before `t` reduce with `t` as lookahead (below a bracket
        // `t` itself pushed).
        while regions.last().is_some_and(|r| r.0 <= t.start) {
            regions.pop();
            let top = if opens_bracket(t.name) { cmdarg.pop() } else { None };
            cmdarg.pop();
            cmdarg.extend(top);
        }
        let mut resumed = false;
        if discarding {
            if !starts_stmt(t.name) {
                if t.name == "$end" {
                    break;
                }
                // A discarded clause keyword leaves its `then` without a clause.
                if matches!(t.name, "kWHEN" | "kELSIF" | "kIN" | "kRESCUE") {
                    dangling_then = true;
                }
                if t.name == "kRESCUE"
                    && let Some(&o) = w.owner.get(&t.start)
                {
                    lost_rescue.insert(o);
                }
                continue;
            }
            discarding = false;
            resumed = true;
            resume = t.start;
            let resumed_parse = first_failure(&stack, &w, &toks[i..]);
            (fails_at, bad_returns) = (resumed_parse.0, resumed_parse.1);
            if let Some(new) = resumed_parse.2.filter(|_| !interpolated(&toks[..i])) {
                // (The token it resumes at is the one already read.)
                toks.truncate(i + 1);
                toks.extend_from_slice(&new.toks[1..]);
                by_offset = index(&toks);
                w.replace_from(new.from, new.walk);
                lexer_error = new.lexer_error;
                relexed = relexed.min(new.from);
            }
            (stmt_depth, mlhs_ok, mlhs_comma) = (stack.len(), true, None);
            item.clear();
        }
        if matches!(t.name, "kDEF" | "kCLASS" | "kMODULE") {
            circular_arg = None;
        }
        let name = &text[t.start..t.end];
        let read = t.name == "tIDENTIFIER"
            && !matches!(prev, "tDOT" | "tANDDOT" | "tCOLON2" | "kDEF")
            && !toks.get(i + 1).is_some_and(|n| matches!(n.name, "tEQL" | "tOP_ASGN" | "tLPAREN2"));
        // (A default value recovery resumes at is a statement of its own, its parameter undeclared.)
        if (!resumed && circular.iter().any(|c| c.0 == t.start)) || (read && circular_arg == Some(name)) {
            out.push((t.start, t.end, format!("circular argument reference {name}")));
            circular_arg = Some(name);
            pending_yy = Some(t.end);
        }
        if t.name == "kRETURN" && !in_def && bad_returns.contains(&t.start) {
            out.push((t.start, t.end, "Invalid return in class/module body".to_string()));
            pending_yy = Some(t.end);
        }
        if let Some(&end) = w.cmd_args.get(&t.start) {
            let top = if opens_bracket(t.name) { cmdarg.pop() } else { None };
            cmdarg.push(true);
            cmdarg.extend(top);
            regions.push((end, stack.len()));
        }
        // Multiple-assignment items (`a, b = ...`, which a resumed `x, y` parses as): the builder
        // checks each one as its `,` arrives (before any grammar failure further on); a keyword or
        // a `&.` call is an error (and yyerror).
        if t.name == "tCOMMA"
            && stack.len() == stmt_depth
            && mlhs_ok
            && let Some((s, e, msg)) = mlhs_item_error(&item, in_def)
        {
            out.push((s, e, msg.to_string()));
            regions.retain(|r| r.1 < stack.len());
            (status, discarding, fails_at, mlhs_ok) = (3, true, usize::MAX, false);
            continue;
        }
        let top = stack.last().unwrap();
        // `rescue`/`else`/`ensure` left over from a popped construct still fit a body that takes
        // them (`else` without `rescue` is an error of its own from 2.6).
        let clause_fits = matches!(t.name, "kRESCUE" | "kELSE" | "kENSURE")
            && (matches!(top.name, "kDEF" | "kCLASS" | "kMODULE" | "kSCLASS" | "kBEGIN")
                || (top.name == "kDO" && target >= 2.5));
        let misplaced = w.owner.get(&t.start).is_some_and(|&o| o != top.key);
        // ...as does an `else` whose `rescue` recovery discarded.
        let lost = t.name == "kELSE" && !misplaced && lost_rescue.contains(&top.key);
        if ((misplaced && clause_fits) || lost) && t.name == "kELSE" && target >= 2.6 {
            out.push((t.start, t.end, "else without rescue is useless".to_string()));
            if lost {
                useless_else.insert(top.key);
            }
        }
        let error = (!resumed && w.violations.get(&t.start).is_some_and(|&ctx| ctx >= resume))
            || i >= fail_index(&by_offset, fails_at)
            || (is_closer(t.name) && t.name != top.closer)
            || (misplaced && !clause_fits)
            || w.forwarding.get(&t.start).is_some_and(|kw| !stack.iter().any(|f| f.key == *kw))
            || (t.name == "$end" && (stack.len() > 1 || wants_operand(prev)))
            || kdo_block
            || t.name == "tLABEL_NL"
            || (t.name == "kTHEN" && dangling_then)
            // A label cannot start a multiple-assignment item.
            || (t.name == "tLABEL" && mlhs_comma.is_some_and(|c| c + 1 == i))
            // A list of chains (`a, b`) the statement ends without an `=`.
            || (matches!(t.name, "tNL" | "tSEMI" | "$end")
                && stack.len() == stmt_depth
                && mlhs_ok
                && mlhs_comma.is_some()
                && is_chain(&item))
            || (t.name == "tCOMMA" && stack.len() == stmt_depth && mlhs_ok && call_with_args(&item));
        // A semantic error's yyerror fires while reducing, with the next token as lookahead.
        let mut yyerror = false;
        while next_action < actions.len() && actions[next_action] <= t.start {
            next_action += 1;
            yyerror = true;
        }
        if pending_yy.is_some_and(|o| o <= t.start) {
            pending_yy = None;
            yyerror = true;
        }
        if error || yyerror {
            if t.name == "kTHEN" {
                dangling_then = false;
            }
            // The reduction's error comes first: racc is recovering when it reads the token.
            if status == 0 && error && !yyerror {
                let name = match t.name {
                    _ if w.do_block.contains(&t.start) || kdo_block => "kDO_BLOCK",
                    _ if w.brace_arg.contains(&t.start) => "tLBRACE_ARG",
                    "tLABEL_NL" => "tNL",
                    n => n,
                };
                out.push((t.start, t.end, format!("unexpected token {name}")));
            }
            let top = stack.last().unwrap();
            if error
                && top.name == "kDEF"
                && prev != "kDEF"
                && w.term_headers.contains(&top.key)
                && top.body.is_none_or(|b| t.start < b)
            {
                in_kwarg = true;
            }
            // After a complete statement LALR default reductions have already reduced the enclosing
            // body: from 2.7 at the top level that is the whole program and racc gives up; from 2.4
            // a block's body reduces with its parameters, leaving no state to shift `error` in it.
            let complete = prev.is_empty() || matches!(prev, "tNL" | "tSEMI") || ends_expr(prev);
            if target >= 2.7 && stack.len() == 1 && complete && error {
                out.push(gave_up(t.start));
                break;
            }
            status = 3;
            let unbegun = |f: &Frame| f.body.is_none_or(|b| t.start < b);
            // The statement before the error is the body's own (no construct opened since).
            let direct = !unbegun(stack.last().unwrap());
            // Right at the start of the body, it reduces as empty.
            let empty_body = stack.last().unwrap().body == Some(prev_end);
            while stack.len() > 1 && unbegun(stack.last().unwrap()) {
                stack.pop();
            }
            if (complete || empty_body)
                && direct
                && target >= 2.4
                && matches!(stack.last().unwrap().name, "kDO" | "tLCURLY")
            {
                // The block body's reduction runs its action, which pops cmdarg.
                stack.pop();
                cmdarg.pop();
                while stack.len() > 1 && unbegun(stack.last().unwrap()) {
                    stack.pop();
                }
            }
            regions.retain(|r| r.1 < stack.len());
            // The failing token is retried in the `error . stmt` state.
            if t.name == "$end" {
                break;
            }
            fails_at = usize::MAX;
            if !starts_stmt(t.name) {
                discarding = true;
                continue;
            }
            resume = t.start;
            let resumed_parse = first_failure(&stack, &w, &toks[i..]);
            (fails_at, bad_returns) = (resumed_parse.0, resumed_parse.1);
            if let Some(new) = resumed_parse.2.filter(|_| !interpolated(&toks[..i])) {
                // (The token it resumes at is the one already read.)
                toks.truncate(i + 1);
                toks.extend_from_slice(&new.toks[1..]);
                by_offset = index(&toks);
                w.replace_from(new.from, new.walk);
                lexer_error = new.lexer_error;
                relexed = relexed.min(new.from);
            }
            (stmt_depth, mlhs_ok, mlhs_comma) = (stack.len(), true, None);
            item.clear();
        }
        if t.name == "tCOMMA" && stack.len() == stmt_depth && mlhs_ok {
            mlhs_ok = is_chain(&item);
            if mlhs_ok {
                mlhs_comma = Some(i);
            }
            item.clear();
        } else if stack.len() == stmt_depth || (is_closer(t.name) && stack.len() == stmt_depth + 1) {
            item.push(t);
        }
        // Assigning a constant while the parser believes it is in a def (see in_def): the
        // builder's error, then recovery from the `=`.
        if let Some(&(s, e)) =
            w.const_writes.get(&t.start).filter(|_| in_def || w.endless_const_writes.contains_key(&t.start))
        {
            out.push((s, e, "dynamic constant assignment".to_string()));
            while stack.len() > 1 && stack.last().unwrap().body.is_none_or(|b| t.start < b) {
                stack.pop();
            }
            if at_body_start(&toks, fail_index(&by_offset, s), &w, &stack) {
                stack.pop();
            }
            regions.retain(|r| r.1 < stack.len());
            (status, discarding, fails_at) = (3, true, usize::MAX);
            // Recovery discards an endless def (#354): at the top level racc gives up, elsewhere
            // in_def stays set (as for a popped def).
            if let Some(&kw) = w.endless_const_writes.get(&t.start) {
                while stack.len() > 1 && stack.last().unwrap().key > kw {
                    stack.pop();
                }
                regions.retain(|r| r.1 < stack.len());
                if stack.len() == 1 {
                    out.push(gave_up(t.start));
                    break;
                }
                in_def = true;
            }
            continue;
        }
        // The body with a useless `else` reduces at its `end`: the builder's yyerror, and racc
        // recovers inside the construct, retrying (and so discarding) the `end`.
        if t.name == "kEND" && useless_else.remove(&stack.last().unwrap().key) {
            regions.retain(|r| r.1 < stack.len());
            (status, discarding, fails_at) = (3, true, usize::MAX);
            continue;
        }
        if is_closer(t.name) {
            if stack.len() > 1 {
                let f = stack.pop().unwrap();
                if action_frame(f.name) && !(matches!(f.name, "kCLASS" | "kMODULE") && in_def) {
                    cmdarg.pop();
                }
                match f.name {
                    "kDEF" | "kSCLASS" => in_def = f.in_def,
                    // A def popped by recovery never restores the parser's in_def flag. The
                    // action's error (yyerror) starts recovery without an `unexpected token`;
                    // from 2.7 racc gives up when the construct is the file's first statement.
                    "kCLASS" | "kMODULE" if in_def => {
                        let (len, what) = if f.name == "kCLASS" { (5, "class") } else { (6, "module") };
                        out.push((f.key, f.key + len, format!("{what} definition in method body")));
                        let first = toks.iter().find(|t| t.name != "tNL").is_some_and(|t| t.start == f.key);
                        if target >= 2.7 && stack.len() == 1 && first {
                            out.push(gave_up(t.start));
                            break;
                        }
                        if at_body_start(&toks, fail_index(&by_offset, f.key), &w, &stack) {
                            stack.pop();
                        }
                        regions.retain(|r| r.1 < stack.len());
                        (status, discarding, fails_at, prev) = (3, true, usize::MAX, t.name);
                        continue;
                    }
                    _ => {}
                }
            }
        } else if let Some(closer) = closer_of(t.name).filter(|_| !(t.name == "kDEF" && w.endless.contains(&t.start))) {
            let sclass = t.name == "kCLASS" && toks.get(i + 1).is_some_and(|n| n.name == "tLSHFT");
            let name = if sclass { "kSCLASS" } else { t.name };
            stack.push(Frame { name, key: t.start, closer, body: w.body.get(&t.start).copied(), in_def });
            if action_frame(name) {
                cmdarg.push(false);
            }
            match name {
                "kDEF" => in_def = true,
                "kSCLASS" => in_def = false,
                _ => {}
            }
        }
        if t.name == "$end" {
            break;
        }
        status = status.saturating_sub(1);
        prev = t.name;
        prev_end = t.end;
        if matches!(t.name, "tNL" | "tSEMI" | "kTHEN") {
            dangling_then = false;
        }
        if matches!(t.name, "tNL" | "tSEMI") {
            (stmt_depth, mlhs_ok, mlhs_comma) = (stack.len(), true, None);
            item.clear();
        }
    }
    (out, relexed)
}
