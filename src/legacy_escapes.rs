//! The parser gem's checks of the escape sequences in string-like literals (`lexer-strings.rl`),
//! for targets below 3.3. Prism has its own errors for them (`escape_invalid_..`), accepts a few
//! escapes the gem rejects (`"\u{}"`) and rejects a few the gem accepts (`"\M-é"`).

use ruby_prism::Token;

/// What stops the lexer: a fatal diagnostic, or an exception RuboCop reports without a position.
pub enum Stop {
    Fatal(usize, usize, &'static str),
    Raised(String),
}

pub type Error = (usize, usize, &'static str);

const INVALID: &str = "invalid escape character syntax";
const UNICODE: &str = "invalid Unicode escape";
const UNTERMINATED: &str = "unterminated Unicode escape";
const HEX: &str = "invalid hex escape";

/// The errors that do not stop the lexer, and the one that does with the offset of its escape.
pub fn errors(tokens: &[Token], text: &str, target: f64) -> (Vec<Error>, Option<(usize, Stop)>) {
    let mut s = Scan { text, target, regexp: false, character: false, errors: Vec::new() };
    if !text.contains('\\') {
        return (s.errors, None);
    }
    // The literals open around a token: what its escapes are (None: it has none).
    #[derive(Clone, Copy, PartialEq)]
    enum Literal {
        Raw,
        Escapes,
        Regexp,
    }
    let mut open: Vec<Literal> = Vec::new();
    let mut done = 0;
    for (i, t) in tokens.iter().enumerate() {
        let opener = text.get(t.start..t.end).unwrap_or("");
        let next = tokens.get(i + 1).map_or("", |n| n.kind);
        match t.kind {
            // `:foo`: no content or end follows its SYMBOL_BEGIN.
            "SYMBOL_BEGIN" if !matches!(next, "STRING_CONTENT" | "EMBEXPR_BEGIN" | "EMBVAR" | "STRING_END" | "EOF") => {
            }
            "STRING_BEGIN" | "SYMBOL_BEGIN" | "HEREDOC_START" => {
                let raw = opener.contains('\'') || opener.starts_with("%q") || opener.starts_with("%s");
                open.push(if raw { Literal::Raw } else { Literal::Escapes });
            }
            "PERCENT_LOWER_W" | "PERCENT_LOWER_I" => open.push(Literal::Raw),
            "BACKTICK" | "XSTRING_BEGIN" | "PERCENT_LOWER_X" | "PERCENT_UPPER_W" | "PERCENT_UPPER_I" => {
                open.push(Literal::Escapes)
            }
            "REGEXP_BEGIN" => open.push(Literal::Regexp),
            "STRING_END" | "REGEXP_END" | "LABEL_END" | "HEREDOC_END" => {
                open.pop();
            }
            "CHARACTER_LITERAL" | "STRING_CONTENT" => {
                s.character = t.kind == "CHARACTER_LITERAL";
                let literal = if s.character { Literal::Escapes } else { *open.last().unwrap_or(&Literal::Raw) };
                if literal == Literal::Raw {
                    continue;
                }
                s.regexp = literal == Literal::Regexp;
                let mut at = if t.start < done && done < t.end { done } else { t.start };
                while let Some(b) = text.get(at..t.end).and_then(|c| c.find('\\')).map(|b| at + b) {
                    match s.escape(b) {
                        Ok(end) => at = end,
                        Err(stop) => return (s.errors, Some((b, stop))),
                    }
                }
                done = at;
            }
            "__END__" => break,
            _ => {}
        }
    }
    (s.errors, None)
}

struct Scan<'t> {
    text: &'t str,
    target: f64,
    regexp: bool,
    /// In `?\u{41}`.
    character: bool,
    errors: Vec<Error>,
}

fn blank(c: Option<char>) -> bool {
    matches!(c, Some(' ' | '\t'))
}

impl Scan<'_> {
    fn at(&self, i: usize) -> Option<char> {
        self.text.get(i..)?.chars().next()
    }

    fn is(&self, i: usize, c: char) -> bool {
        self.at(i) == Some(c)
    }

    /// The index after the character at `i`.
    fn after(&self, i: usize) -> usize {
        i + self.at(i).map_or(0, char::len_utf8)
    }

    fn digits(&self, i: usize) -> usize {
        self.text.as_bytes()[i..].iter().take_while(|b| b.is_ascii_hexdigit()).count()
    }

    /// `escaped_nl?`
    fn newline(&self, i: usize) -> usize {
        if self.text[i..].starts_with("\\\n") { i + 2 } else { i }
    }

    /// The escape whose backslash is at `b`: the index after it.
    fn escape(&mut self, b: usize) -> Result<usize, Stop> {
        let i = b + 1;
        let token = b - usize::from(self.character);
        let fatal = |start, end, message| Err(Stop::Fatal(start, end, message));
        match self.at(i) {
            None => Ok(i),
            Some('x') => match self.digits(i + 1) {
                0 => {
                    let end = self.text[b..].char_indices().nth(5).map_or(self.text.len(), |(n, _)| b + n);
                    fatal(b, end, HEX)
                }
                n => Ok(i + 1 + n.min(2)),
            },
            Some('u') if self.is(i + 1, '{') => self.unicode_list(b),
            Some('u') => match self.digits(i + 1) {
                n if n >= 4 => {
                    let digits = &self.text[i + 1..i + 5];
                    match u32::from_str_radix(digits, 16) {
                        Ok(code @ 0xd800..=0xdfff) => {
                            Err(Stop::Raised(format!("Invalid codepoint 0x{code:x} in utf-8.")))
                        }
                        _ => Ok(i + 5),
                    }
                }
                n if self.checks_unicode() => fatal(b, i + 1 + n, UNICODE),
                n => Ok(i + 1 + n),
            },
            Some('c') => {
                let i = self.newline(i + 1);
                if self.text[i..].starts_with("\\M-") {
                    self.control(self.newline(i + 3), b, i + 2)
                } else {
                    self.control(i, b, b + 1)
                }
            }
            Some('C') if self.is(i + 1, '-') => {
                let i = self.newline(i + 2);
                if !self.text[i..].starts_with("\\M") {
                    self.control(i, b, b + 3)
                } else if self.is(i + 2, '-') {
                    self.control(self.newline(i + 3), b, i + 3)
                } else {
                    fatal(token, i + 2, INVALID)
                }
            }
            Some('M') if self.is(i + 1, '-') => {
                let i = self.newline(i + 2);
                let rest = &self.text[i..];
                if rest.starts_with("\\c") {
                    self.control(self.newline(i + 2), b, i + 2)
                } else if rest.starts_with("\\C-") {
                    self.control(self.newline(i + 3), b, i + 3)
                } else if rest.starts_with("\\C") {
                    fatal(token, i + 2, INVALID)
                } else {
                    self.meta(i, b)
                }
            }
            Some('C' | 'M') => fatal(token, b + 1, INVALID),
            Some(_) => Ok(self.after(i)),
        }
    }

    /// maybe_escaped_ctrl_char at `i`; `token` is where the token ends when it fails.
    fn control(&self, i: usize, b: usize, token: usize) -> Result<usize, Stop> {
        if self.is(i, '?') { Ok(i + 1) } else { self.modified(i, b, token) }
    }

    /// maybe_escaped_char after `\M-`, whose value must fit a byte.
    fn meta(&self, i: usize, b: usize) -> Result<usize, Stop> {
        let c = if self.is(i, '\\') { self.at(i + 1) } else { self.at(i) };
        match c.map(|c| u32::from(c) | 0x80) {
            Some(code @ 0x100..) => Err(Stop::Raised(format!("{code} out of char range."))),
            _ => self.modified(i, b, b + 3),
        }
    }

    /// maybe_escaped_char
    fn modified(&self, i: usize, b: usize, token: usize) -> Result<usize, Stop> {
        let invalid = Err(Stop::Fatal(b - usize::from(self.character), token, INVALID));
        match self.at(i) {
            Some('\\') => match self.at(i + 1) {
                Some('x') if self.digits(i + 2) > 0 => Ok(i + 2 + self.digits(i + 2).min(2)),
                Some('u' | 'U') if self.target >= 3.0 => invalid,
                _ => Ok(self.after(i + 1)),
            },
            Some('\0'..='\x08' | '\x0e'..='\x1f') if self.target >= 2.7 => invalid,
            _ => Ok(self.after(i)),
        }
    }

    /// emit_invalid_escapes?
    fn checks_unicode(&self) -> bool {
        self.target < 3.2 || !self.regexp
    }

    /// `\u{..}`: the scanner takes the longest match of its alternatives.
    fn unicode_list(&mut self, b: usize) -> Result<usize, Stop> {
        let first = b + 3;
        let last_char = |p: usize| {
            let width = self.text[..p].chars().next_back().map_or(0, char::len_utf8);
            Stop::Fatal(p - width, p, UNTERMINATED)
        };
        let mut points: Vec<(usize, usize)> = Vec::new();
        let mut i = first;
        loop {
            while blank(self.at(i)) {
                i += 1;
            }
            let digits = self.digits(i);
            let start = i;
            i += digits;
            if (1..=6).contains(&digits) && (blank(self.at(i)) || self.is(i, '}')) {
                points.push((start, i));
                let mut close = i;
                while blank(self.at(close)) {
                    close += 1;
                }
                if self.is(close, '}') {
                    // A character literal has one code point.
                    if self.character && points.len() > 1 {
                        return Err(last_char(close));
                    }
                    self.code_points(first, close, &points)?;
                    return Ok(close + 1);
                }
                continue;
            }
            while self.at(i).is_some_and(|c| c != '}') && !blank(self.at(i)) {
                i = self.after(i);
            }
            let ends_in_other = i > start && !self.text.as_bytes()[i - 1].is_ascii_hexdigit();
            let hex_first = self.text[start + digits..i].chars().all(|c| !c.is_ascii_hexdigit());
            if !self.is(i, '}') {
                return Err(last_char(i));
            }
            // `u{not hex}` or `u{}`
            if start == first && digits == 0 && hex_first {
                if self.checks_unicode() {
                    return Err(Stop::Fatal(b, i + 1, UNICODE));
                }
                if i == start {
                    return Ok(i + 1);
                }
            }
            return Err(last_char(if ends_in_other && hex_first { i + 1 } else { i }));
        }
    }

    /// unicode_points
    fn code_points(&mut self, first: usize, close: usize, points: &[(usize, usize)]) -> Result<(), Stop> {
        if self.target < 2.4 {
            let list = &self.text[first..close];
            let spaces = list.as_bytes().windows(2).position(|w| w.iter().all(|c| matches!(c, b' ' | b'\t')));
            let at = if list.starts_with([' ', '\t']) {
                Some(first)
            } else if let Some(p) = spaces {
                Some(first + p + 1)
            } else {
                list.ends_with([' ', '\t']).then_some(close)
            };
            if let Some(at) = at {
                return Err(Stop::Fatal(at, at + 1, UNICODE));
            }
        }
        for &(start, end) in points {
            let message = match u32::from_str_radix(&self.text[start..end], 16) {
                Ok(0xd800..=0xdfff) => UNICODE,
                Ok(0x110000..) => "invalid Unicode codepoint (too large)",
                _ => continue,
            };
            self.errors.push((start, end, message));
            break;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    fn first(source: &str, target: f64) -> String {
        let (result, tokens) = ruby_prism::parse_with_version_and_tokens(source.as_bytes(), "3.3.0", true, true);
        let _ = result.errors().count();
        match super::errors(&tokens, source, target) {
            (_, Some((_, super::Stop::Fatal(start, end, message)))) => format!("{start}...{end} {message}"),
            (_, Some((_, super::Stop::Raised(message)))) => message,
            (errors, None) => errors.iter().map(|e| format!("{}...{} {}", e.0, e.1, e.2)).collect(),
        }
    }

    /// Recorded with the parser gem 3.3.12.
    #[test]
    fn like_the_parser_gem() {
        for (source, target, want) in [
            (r#""a\xgb" + 1"#, 3.2, "2...7 invalid hex escape"),
            (r#""a\xg"é"#, 3.2, "2...8 invalid hex escape"),
            (r#""a\u12b""#, 3.2, "2...7 invalid Unicode escape"),
            (r"/a\u12b/", 3.2, ""),
            (r"/a\u12b/", 2.7, "2...7 invalid Unicode escape"),
            (r#""a\u{}b""#, 3.2, "2...6 invalid Unicode escape"),
            (r"/a\u{}b/", 3.2, ""),
            (r#""a\u{41 zz}b""#, 3.2, "10...11 unterminated Unicode escape"),
            (r#""a\u{41,42}b""#, 3.2, "9...10 unterminated Unicode escape"),
            (r#""a\u{41 D800 110000}b""#, 3.2, "8...12 invalid Unicode escape"),
            (r#""a\u{41  42}""#, 2.3, "8...9 invalid Unicode escape"),
            (r#""a\u{41  42}""#, 2.4, ""),
            (r"?\u{41 42}", 3.2, "8...9 unterminated Unicode escape"),
            (r#""\uD800""#, 3.2, "Invalid codepoint 0xd800 in utf-8."),
            (r#""a\Cb""#, 3.2, "2...3 invalid escape character syntax"),
            (r#""a\M-\u0041b""#, 3.2, "2...5 invalid escape character syntax"),
            (r#""a\M-\u0041b""#, 2.7, ""),
            (r#""a\M-éb\cé""#, 3.2, ""),
            (r#""\M-あ""#, 3.2, "12482 out of char range."),
            (r"'\x' + %w[\u] + %q(\C)", 3.2, ""),
        ] {
            assert_eq!(first(source, target), want, "{source} {target}");
        }
    }
}
