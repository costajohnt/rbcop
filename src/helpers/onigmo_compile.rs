//! Onigmo compile errors (`Regexp.new`) for a static regexp literal that Prism's regexp checker
//! does not report. The parser gem's builder (`static_regexp`) and the Prism translation both
//! compile every static regexp, so RuboCop reports these as Lint/Syntax at every target.
//!
//! Checked: group names and references (`\k<..>`, `\g<..>`, `\1`), repeat ranges (`{3,2}`,
//! `{100001}`), character classes (unclosed or empty ones, ranges, POSIX bracket names), unbalanced
//! parentheses, and look-behind bodies that are not fixed-length. Messages and their order are
//! Onigmo's (Ruby 4.0): parse errors left to right, then reference errors, then look-behind.
//!
//! ponytail: anything this scanner does not model (`(?x)`, conditionals, `\x{..}`,
//! `\c`/`\M-`/`\C-` escapes, multi-digit backrefs, `\p{..}` names, alternation inside a
//! look-behind's groups) is treated as valid, so the check never invents an error; the gaps are in
//! docs/known-gaps.md.

/// The scanner met something it does not model.
#[derive(Debug, PartialEq)]
pub struct Unmodelled;

/// A regexp literal's source as the parser gem has it: without its line continuations.
pub fn without_continuations(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut chars = source.chars();
    while let Some(c) = chars.next() {
        match (c, if c == '\\' { chars.next() } else { None }) {
            ('\\', Some('\n')) => {}
            (c, next) => out.extend([Some(c), next].into_iter().flatten()),
        }
    }
    out
}

/// `check` for a regexp literal with `flags` in the file `text`. Ruby decodes the byte escapes before
/// Onigmo sees the pattern, so an invalid one is reported first.
// ponytail: the escapes of an EUC-JP (`e`) or Windows-31J (`s`) regexp are not decoded.
pub fn check_literal(source: &str, flags: &str, text: &str) -> Result<Option<String>, Unmodelled> {
    let extended = flags.contains('x');
    let binary = !flags.contains('u') && crate::source::binary_encoding(text);
    if !binary
        && !flags.contains(['n', 'e', 's'])
        && let Some(message) = invalid_byte_escape(source.as_bytes(), extended)
    {
        return Ok(Some(message.into()));
    }
    check(source, extended, binary)
}

/// re.c's unescape_nonascii for a UTF-8 regexp: `\xC3\xA9` and `\303\251` are the bytes of one
/// character, and must be a whole valid one.
// ponytail: stops at `(?x)`, which changes what a comment is, and at `\c`, `\C-` and `\M-` escapes.
fn invalid_byte_escape(b: &[u8], extended: bool) -> Option<&'static str> {
    let at = |i: usize| b.get(i).copied();
    // The byte of the escape at `i` and where the escape ends, or the error (None: not modelled).
    let escaped = |i: usize| -> Result<(u8, usize), Option<&'static str>> {
        let (from, max, radix) = match at(i + 1).ok_or(None)? {
            b'x' => (i + 2, 2, 16),
            b'0'..=b'7' => (i + 1, 3, 8),
            b'\\' | b'n' | b't' | b'r' | b'f' | b'v' | b'a' | b'e' => return Ok((0, i + 2)),
            b'c' | b'C' | b'M' => return Err(None),
            // `\/` is a `/`.
            b'/' => return Err(Some("too short escaped multibyte character")),
            _ => return Err(Some("unexpected escape sequence")),
        };
        let digits = b[from..].iter().take(max).take_while(|c| (**c as char).is_digit(radix)).count();
        let digits = std::str::from_utf8(&b[from..from + digits]).unwrap();
        let value = u32::from_str_radix(digits, radix).map_err(|_| None)?;
        Ok((value as u8, from + digits.len()))
    };
    let (mut i, mut classes) = (0, 0usize);
    while let Some(c) = at(i) {
        i += 1;
        match c {
            b'\\' if matches!(at(i), Some(b'x' | b'0'..=b'7')) => {
                let (first, mut end) = match escaped(i - 1) {
                    Ok(byte) => byte,
                    Err(e) => return e,
                };
                // Below 0x80 it is a character of its own, or a backreference.
                let mut bytes = vec![first];
                while let Err(e) = std::str::from_utf8(&bytes) {
                    if e.error_len().is_some() {
                        return Some("invalid multibyte escape");
                    }
                    if at(end) != Some(b'\\') {
                        return Some("too short escaped multibyte character");
                    }
                    let (byte, next) = match escaped(end) {
                        Ok(byte) => byte,
                        Err(e) => return e,
                    };
                    bytes.push(byte);
                    end = next;
                }
                i = end;
            }
            b'\\' if matches!(at(i), Some(b'c' | b'C' | b'M')) => return None,
            b'\\' => i += 1,
            b'[' => classes += 1,
            b']' => classes = classes.saturating_sub(1),
            b'#' if extended && classes == 0 => {
                while at(i).is_some_and(|c| c != b'\n') {
                    i += 1;
                }
            }
            b'(' if classes == 0 && b[i..].starts_with(b"?#") => {
                let mut end = i;
                while let Some(c) = at(end).filter(|c| *c != b')') {
                    end += if c == b'\\' { 2 } else { 1 };
                }
                // One left open is no comment.
                if end < b.len() {
                    i = end;
                }
            }
            b'(' if classes == 0 && at(i) == Some(b'?') => {
                let options = b[i + 1..].iter().take_while(|c| c.is_ascii_lowercase() || **c == b'-');
                if options.clone().any(|c| *c == b'x') {
                    return None;
                }
            }
            _ => {}
        }
    }
    None
}

/// Whether Onigmo compiles `source` (`extended`: the literal has the `x` flag): its error message
/// (without the `: /source/` suffix), or None when it does. `binary`: see `Scan`.
pub fn check(source: &str, extended: bool, binary: bool) -> Result<Option<String>, Unmodelled> {
    let mut s = Scan { c: source.chars().collect(), extended, binary, ..Scan::default() };
    match s.alternation(false) {
        Err(Stop::Error(m)) => return Ok(Some(m)),
        Err(Stop::Unknown) => return Err(Unmodelled),
        Ok(()) => {}
    }
    if s.i < s.c.len() {
        return Ok(Some("unmatched close parenthesis".into()));
    }
    Ok(s.reference_error())
}

enum Stop {
    Error(String),
    Unknown,
}

enum Ref {
    /// `\1` .. `\9`, `\k<n>`
    Num(usize),
    /// `\k<-n>`: n, and the groups opened before it
    Rel(usize, usize),
    /// `\g<n>`
    CallNum(usize),
    /// `\g<name>`
    CallName(String),
}

#[derive(Default)]
struct Scan {
    c: Vec<char>,
    /// The regexp is not a Unicode one (a binary source): only the POSIX property names exist.
    binary: bool,
    i: usize,
    /// The `x` flag: whitespace and `# ..` comments outside classes do not count.
    extended: bool,
    /// Capture groups opened so far.
    groups: usize,
    /// Group names defined so far.
    names: Vec<String>,
    refs: Vec<Ref>,
    /// Open groups and nested classes.
    depth: usize,
    /// Where `posix_end` last stopped, and its answer.
    posix_seen: (usize, bool),
    /// Look-behind nesting depth.
    lookbehind: usize,
    /// Negative look-behind nesting depth: no capture group may open under one.
    neg_lookbehind: usize,
    bad_lookbehind: bool,
}

type R = Result<(), Stop>;

const POSIX: [&str; 14] = [
    "alnum", "alpha", "ascii", "blank", "cntrl", "digit", "graph", "lower", "print", "punct", "space", "upper", "xdigit",
    "word",
];

/// `\p{..}` names Onigmo accepts (folded as it folds them), checked against Ruby 4.0: POSIX
/// classes, general categories (short and long), common binary properties and major scripts.
const PROPERTY_NAMES: &[&str] = &[
    "alnum", "alpha", "ascii", "blank", "cntrl", "digit", "graph", "lower", "print", "punct", "space", "upper", "xdigit",
    "word", "any", "l", "lu", "ll", "lt", "lm", "lo", "lc", "m", "mn", "mc", "me", "n", "nd", "nl", "no", "p", "pc", "pd",
    "ps", "pe", "pi", "pf", "po", "s", "sm", "sc", "sk", "so", "z", "zs", "zl", "zp", "c", "cc", "cf", "cs", "co", "cn",
    "letter", "casedletter", "mark", "number", "punctuation", "symbol", "separator", "other", "alphabetic", "uppercase",
    "lowercase", "whitespace", "emoji", "latin", "latn", "greek", "cyrillic", "arabic", "hebrew", "han", "hiragana",
    "katakana", "hangul", "thai", "common", "inherited", "unknown", "inbasiclatin",
];

fn err<T>(m: &str) -> Result<T, Stop> {
    Err(Stop::Error(m.into()))
}

/// What `Scan::group` read.
enum Group {
    Atom,
    /// `(?i)`
    Options,
    /// `(?#..)`
    Comment,
}

/// A class item's value: a character, or something that is not one (`\d`, `[:alpha:]`, a set).
#[derive(Clone, Copy, PartialEq)]
enum Item {
    Char(u32),
    Type,
    Posix,
    Set,
    Unknown,
}

impl Scan {
    /// The errors Onigmo finds once the pattern is parsed.
    fn reference_error(&self) -> Option<String> {
        let numbered = self.refs.iter().any(|r| matches!(r, Ref::Num(..) | Ref::Rel(..) | Ref::CallNum(..)));
        if !self.names.is_empty() && numbered {
            return Some("numbered backref/call is not allowed. (use name)".into());
        }
        for r in &self.refs {
            match r {
                Ref::CallNum(n) if *n > self.groups => return Some(format!("undefined group <{n}> reference")),
                Ref::CallName(name) if !self.names.contains(name) => return Some(format!("undefined name <{name}> reference")),
                _ => {}
            }
        }
        let missing = |r: &Ref| match r {
            Ref::Num(n) => *n > self.groups,
            Ref::Rel(k, before) => k > before,
            _ => false,
        };
        if self.refs.iter().any(missing) {
            return Some("invalid backref number/name".into());
        }
        self.bad_lookbehind.then(|| "invalid pattern in look-behind".into())
    }

    fn peek(&self, k: usize) -> Option<char> {
        self.c.get(self.i + k).copied()
    }

    fn variable_in_lookbehind(&mut self) {
        if self.lookbehind > 0 {
            self.bad_lookbehind = true;
        }
    }

    /// A capture group opens (`(`, `(?<name>`, `(?'name'`): Onigmo allows none inside a negative
    /// look-behind, at any depth (`(?<!(?:(a)))`, `(?<!(?<=(a)))`).
    fn capture(&mut self) {
        self.groups += 1;
        if self.neg_lookbehind > 0 {
            self.bad_lookbehind = true;
        }
    }

    /// Alternatives up to `)` (when `group`) or the end.
    fn alternation(&mut self, group: bool) -> R {
        let mut empty = true;
        loop {
            self.skip_extended();
            let Some(ch) = self.peek(0) else { break };
            match ch {
                ')' => return Ok(()),
                '|' => {
                    self.i += 1;
                    empty = true;
                    continue;
                }
                '*' | '+' | '?' if empty => return err("target of repeat operator is not specified"),
                '(' => match self.group()? {
                    Group::Atom => self.quantifiers()?,
                    // What follows is a pattern of its own.
                    Group::Options => {
                        empty = true;
                        continue;
                    }
                    Group::Comment => continue,
                },
                '[' => {
                    self.i += 1;
                    self.class()?;
                    self.quantifiers()?;
                }
                '\\' => {
                    self.escape()?;
                    self.quantifiers()?;
                }
                '{' if empty => {
                    if self.interval()?.is_some() {
                        return err("target of repeat operator is not specified");
                    }
                    self.i += 1;
                    self.quantifiers()?;
                }
                '*' | '+' | '?' | '{' => self.quantifiers()?,
                _ => {
                    self.i += 1;
                    self.quantifiers()?;
                }
            }
            empty = false;
        }
        if group { err("end pattern with unmatched parenthesis") } else { Ok(()) }
    }

    fn skip_extended(&mut self) {
        while self.extended {
            match self.peek(0) {
                Some('#') => {
                    while self.peek(0).is_some_and(|c| c != '\n') {
                        self.i += 1;
                    }
                }
                Some(c) if c.is_whitespace() => self.i += 1,
                _ => return,
            }
        }
    }

    /// Quantifiers after an atom (`{` that is not an interval is a literal).
    fn quantifiers(&mut self) -> R {
        loop {
            self.skip_extended();
            match self.peek(0) {
                Some('*' | '+' | '?') => {
                    self.variable_in_lookbehind();
                    self.i += 1;
                }
                Some('{') => match self.interval()? {
                    Some(fixed) => {
                        if !fixed {
                            self.variable_in_lookbehind();
                        }
                    }
                    None => self.i += 1,
                },
                _ => return Ok(()),
            }
        }
    }

    /// `{n}`, `{n,}`, `{,m}`, `{n,m}` at `self.i`: Some(fixed length) and consumed, or None when
    /// the brace is a literal.
    fn interval(&mut self) -> Result<Option<bool>, Stop> {
        let start = self.i + 1;
        let mut j = start;
        let digits = |c: &[char], j: &mut usize| {
            let s = *j;
            while c.get(*j).is_some_and(|c| c.is_ascii_digit()) {
                *j += 1;
            }
            c[s..*j].iter().collect::<String>()
        };
        let low = digits(&self.c, &mut j);
        let (high, comma) = if self.c.get(j) == Some(&',') {
            j += 1;
            (digits(&self.c, &mut j), true)
        } else {
            (low.clone(), false)
        };
        if self.c.get(j) != Some(&'}') || (low.is_empty() && high.is_empty()) {
            return Ok(None);
        }
        self.i = j + 1;
        // Onigmo's ONIG_MAX_REPEAT_NUM.
        let num = |s: &str| if s.is_empty() { Ok(None) } else { s.parse::<u64>().map(Some).or(Ok(Some(u64::MAX))) };
        let (lo, hi): (Option<u64>, Option<u64>) = (num(&low)?, num(&high)?);
        if lo.is_some_and(|v| v > 100_000) || hi.is_some_and(|v| v > 100_000) {
            return err("too big number for repeat range");
        }
        if let (Some(l), Some(h)) = (lo, hi)
            && l > h
        {
            return err("upper is smaller than lower in repeat range");
        }
        Ok(Some(!comma))
    }

    /// The scan recurses per group and nested class: deeper than any real pattern is not modelled.
    fn deeper(&mut self) -> R {
        self.depth += 1;
        if self.depth > 500 { Err(Stop::Unknown) } else { Ok(()) }
    }

    fn group(&mut self) -> Result<Group, Stop> {
        self.i += 1; // (
        let mut lookbehind = false;
        let negative = self.peek(2) == Some('!');
        if self.peek(0) == Some('?') {
            match (self.peek(1), self.peek(2)) {
                (Some('#'), _) => {
                    while let Some(c) = self.peek(0) {
                        self.i += 1 + usize::from(c == '\\');
                        if c == ')' {
                            return Ok(Group::Comment);
                        }
                    }
                    // Ruby removes the comments of an `x` literal itself.
                    return err(if self.extended { "invalid conditional pattern" } else { "end pattern in group" });
                }
                (Some('<'), Some('=' | '!')) => {
                    self.i += 3;
                    lookbehind = true;
                }
                (Some('<'), _) | (Some('\''), _) => {
                    let close = if self.peek(1) == Some('<') { '>' } else { '\'' };
                    self.i += 2;
                    if self.peek(0).is_none() && close == '>' {
                        return err("end pattern with unmatched parenthesis");
                    }
                    let name = self.name(close)?;
                    if name.is_empty() {
                        return err("group name is empty");
                    }
                    if !name.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_') {
                        return Err(Stop::Unknown);
                    }
                    self.capture();
                    self.names.push(name);
                }
                (Some(':'), _) => self.i += 2,
                (Some('>' | '=' | '!' | '~'), _) => {
                    self.variable_in_lookbehind();
                    self.i += 2;
                }
                _ => {
                    // Options: `(?imx-imx)` or `(?imx-imx:`; extended mode is not modelled.
                    let mut j = self.i + 1;
                    while self.c.get(j).is_some_and(|c| matches!(c, 'i' | 'm' | '-')) {
                        j += 1;
                    }
                    match self.c.get(j) {
                        Some(')') => {
                            self.i = j + 1;
                            return Ok(Group::Options);
                        }
                        Some(':') => self.i = j + 1,
                        _ => return Err(Stop::Unknown),
                    }
                }
            }
        } else {
            self.capture();
        }
        if lookbehind {
            self.lookbehind += 1;
            self.neg_lookbehind += usize::from(negative);
        }
        self.deeper()?;
        self.alternation(true)?;
        self.depth -= 1;
        if lookbehind {
            self.lookbehind -= 1;
            self.neg_lookbehind -= usize::from(negative);
        }
        self.i += 1; // )
        Ok(Group::Atom)
    }

    /// A group name up to `close` (consumed).
    fn name(&mut self, close: char) -> Result<String, Stop> {
        let mut name = String::new();
        loop {
            match self.peek(0) {
                Some(c) if c == close => {
                    self.i += 1;
                    return Ok(name);
                }
                Some(c) if c.is_alphanumeric() || c == '_' || c == '-' || c == '+' => {
                    name.push(c);
                    self.i += 1;
                }
                None if name.is_empty() => return err("group name is empty"),
                None if name.chars().all(|c| c.is_alphabetic() || c == '_') => {
                    return err(&format!("invalid group name <{name}>"));
                }
                _ => return Err(Stop::Unknown),
            }
        }
    }

    fn escape(&mut self) -> R {
        let Some(c) = self.peek(1) else { return Err(Stop::Unknown) };
        match c {
            'k' | 'g' if matches!(self.peek(2), Some('<' | '\'')) => {
                let close = if self.peek(2) == Some('<') { '>' } else { '\'' };
                self.i += 3;
                let name = self.name(close)?;
                self.reference(c == 'k', &name)
            }
            '1'..='9' => {
                if self.peek(2).is_some_and(|d| d.is_ascii_digit()) {
                    return Err(Stop::Unknown);
                }
                self.i += 2;
                self.variable_in_lookbehind();
                self.refs.push(Ref::Num(c as usize - '0' as usize));
                Ok(())
            }
            'Z' | 'z' | 'R' | 'X' => {
                self.i += 2;
                self.variable_in_lookbehind();
                Ok(())
            }
            'x' | 'c' | 'C' | 'M' | 'p' | 'P' | 'u' | 'o' => self.class_escape().map(|_| ()),
            _ => {
                self.i += 2;
                Ok(())
            }
        }
    }

    /// `\k<..>` (backref) or `\g<..>` (call) with its name.
    fn reference(&mut self, backref: bool, name: &str) -> R {
        if name.is_empty() {
            return err("group name is empty");
        }
        if backref {
            self.variable_in_lookbehind();
            // A backref has no relative-forward form: `\k<+1>` is looked up as a name.
            if name.starts_with('+') {
                return err(&format!("undefined name <{name}> reference"));
            }
        }
        let first = name.chars().next().unwrap();
        if first.is_ascii_digit() || ((first == '-' || first == '+') && name.len() > 1) {
            let Ok(n) = name.parse::<i64>() else { return Err(Stop::Unknown) };
            match (backref, n) {
                (_, 0) => return Err(Stop::Unknown),
                (true, n) if n > 0 && !name.starts_with('+') => self.refs.push(Ref::Num(n as usize)),
                (true, n) if n < 0 => self.refs.push(Ref::Rel((-n) as usize, self.groups)),
                (false, n) if n > 0 && !name.starts_with('+') => self.refs.push(Ref::CallNum(n as usize)),
                _ => return Err(Stop::Unknown),
            }
            return Ok(());
        }
        // `\k<name+level>` / `\k<name-level>`
        let base = match name.find(['+', '-']) {
            Some(k) if backref && name[k + 1..].chars().all(|c| c.is_ascii_digit()) && k + 1 < name.len() => &name[..k],
            Some(_) => return Err(Stop::Unknown),
            None => name,
        };
        if !first.is_alphabetic() && first != '_' {
            return Err(Stop::Unknown);
        }
        if backref {
            if !self.names.iter().any(|n| n == base) {
                return err(&format!("undefined name <{base}> reference"));
            }
        } else {
            self.refs.push(Ref::CallName(base.to_string()));
        }
        Ok(())
    }

    /// An escape that stands for one character (or a character type) at `self.i`, consumed.
    fn class_escape(&mut self) -> Result<Item, Stop> {
        let Some(c) = self.peek(1) else { return Err(Stop::Unknown) };
        let hex = |s: &Scan, from: usize, max: usize| {
            let mut j = from;
            while j < from + max && s.c.get(j).is_some_and(|c| c.is_ascii_hexdigit()) {
                j += 1;
            }
            (j, s.c[from..j].iter().collect::<String>())
        };
        let item = match c {
            'd' | 'D' | 'w' | 'W' | 's' | 'S' | 'h' | 'H' => {
                self.i += 2;
                Item::Type
            }
            'p' | 'P' => {
                if self.peek(2) != Some('{') {
                    return Err(Stop::Unknown);
                }
                let mut j = self.i + 3;
                while self.c.get(j).is_some_and(|c| *c != '}') {
                    j += 1;
                }
                if j >= self.c.len() {
                    return Err(Stop::Unknown);
                }
                // `\p{^Name}` negates; the message drops the `^`. Onigmo looks the name up
                // lowercased without spaces, hyphens and underscores.
                let name: String = self.c[self.i + 3..j].iter().collect();
                let name = name.strip_prefix('^').unwrap_or(&name);
                let folded: String = name.chars().filter(|c| !matches!(c, ' ' | '-' | '_')).flat_map(char::to_lowercase).collect();
                if name.is_empty() {
                    return err("invalid character property name {}");
                }
                const POSIX: [&str; 14] = [
                    "alnum", "alpha", "blank", "cntrl", "digit", "graph", "lower", "print", "punct", "space", "upper",
                    "xdigit", "ascii", "word",
                ];
                if self.binary && !POSIX.contains(&folded.as_str()) {
                    return err(&format!("invalid character property name {{{name}}}"));
                }
                // ponytail: only common names are known; Onigmo's full table (scripts, blocks,
                // ages, derived properties) is not modelled, so any other name stops the check.
                if !PROPERTY_NAMES.contains(&folded.as_str()) {
                    return Err(Stop::Unknown);
                }
                self.i = j + 1;
                Item::Type
            }
            'x' => {
                let (j, h) = hex(self, self.i + 2, 2);
                if h.is_empty() {
                    return Err(Stop::Unknown);
                }
                self.i = j;
                Item::Char(u32::from_str_radix(&h, 16).unwrap())
            }
            'u' if self.peek(2) == Some('{') => {
                let (j, h) = hex(self, self.i + 3, 8);
                if h.is_empty() || self.c.get(j) != Some(&'}') {
                    return Err(Stop::Unknown);
                }
                self.i = j + 1;
                Item::Char(u32::from_str_radix(&h, 16).unwrap())
            }
            'u' => {
                let (j, h) = hex(self, self.i + 2, 4);
                if h.len() != 4 {
                    return Err(Stop::Unknown);
                }
                self.i = j;
                Item::Char(u32::from_str_radix(&h, 16).unwrap())
            }
            '0'..='7' => {
                let mut j = self.i + 1;
                while j < self.i + 4 && self.c.get(j).is_some_and(|c| ('0'..='7').contains(c)) {
                    j += 1;
                }
                let o: String = self.c[self.i + 1..j].iter().collect();
                self.i = j;
                Item::Char(u32::from_str_radix(&o, 8).unwrap())
            }
            'c' | 'C' | 'M' | 'o' => return Err(Stop::Unknown),
            _ => {
                self.i += 2;
                match c {
                    'n' => Item::Char(0x0a),
                    't' => Item::Char(0x09),
                    'r' => Item::Char(0x0d),
                    'f' => Item::Char(0x0c),
                    'v' => Item::Char(0x0b),
                    'a' => Item::Char(0x07),
                    'e' => Item::Char(0x1b),
                    c if c.is_ascii_alphanumeric() => Item::Unknown,
                    c => Item::Char(c as u32),
                }
            }
        };
        Ok(item)
    }

    /// One class item at `self.i` (inside `[...]`).
    fn class_item(&mut self) -> Result<Item, Stop> {
        match self.peek(0) {
            Some('[') if self.peek(1) == Some(':') && self.posix_end() => {
                // `[:name:]` or `[:^name:]`; anything else up to a later `:]` is a literal `[`.
                let s = self.i + 2 + usize::from(self.peek(2) == Some('^'));
                let mut j = s;
                while self.c.get(j).is_some_and(|c| !matches!(c, ':' | ']')) && j < s + 20 {
                    j += 1;
                }
                if self.c.get(j) == Some(&':') && self.c.get(j + 1) == Some(&']') {
                    let name: String = self.c[s..j].iter().collect();
                    if !POSIX.contains(&name.as_str()) {
                        return err("invalid POSIX bracket type");
                    }
                    self.i = j + 2;
                    return Ok(Item::Posix);
                }
                self.i += 1;
                Ok(Item::Char('[' as u32))
            }
            Some('[') => {
                self.i += 1;
                self.deeper()?;
                self.class()?;
                self.depth -= 1;
                Ok(Item::Set)
            }
            Some('\\') => self.class_escape(),
            Some(c) => {
                self.i += 1;
                Ok(Item::Char(c as u32))
            }
            None => err("premature end of char-class"),
        }
    }

    /// Whether `[:` at `self.i` has its `:]` before any other unescaped `]` (else it is a set).
    fn posix_end(&mut self) -> bool {
        let mut j = self.i + 2;
        // An earlier look got as far: many `[:` stay linear.
        if j <= self.posix_seen.0 {
            return self.posix_seen.1;
        }
        let found = loop {
            match self.c.get(j) {
                Some(':') if self.c.get(j + 1) == Some(&']') => break true,
                Some(']') | None => break false,
                Some('\\') => j += 2,
                Some(_) => j += 1,
            }
        };
        self.posix_seen = (j, found);
        found
    }

    /// A character class after its `[`, through its `]`.
    fn class(&mut self) -> R {
        if self.peek(0) == Some('^') {
            self.i += 1;
        }
        // A `]` right after the `[` is a literal when another one follows, even an escaped one.
        let mut literal = self.peek(0) == Some(']');
        if literal && !self.c[self.i + 1..].contains(&']') {
            return err("empty char-class");
        }
        loop {
            match self.peek(0) {
                Some(']') if !literal => {
                    self.i += 1;
                    return Ok(());
                }
                Some('&') if self.peek(1) == Some('&') => {
                    self.i += 2;
                    continue;
                }
                _ => {}
            }
            literal = false;
            let start = self.class_item()?;
            // A range: `-` not followed by `]`.
            if self.peek(0) != Some('-') || self.peek(1) == Some(']') {
                continue;
            }
            if self.peek(1) == Some('&') && self.peek(2) == Some('&') {
                self.i += 1;
                continue;
            }
            if self.peek(1) == Some('[') && self.peek(2) != Some(':') {
                // `a-[b]`: a literal `-`, then a set.
                self.i += 1;
                continue;
            }
            if matches!(start, Item::Type | Item::Posix) {
                return err("unmatched range specifier in char-class");
            }
            if start == Item::Set {
                return Err(Stop::Unknown);
            }
            self.i += 1;
            let end = self.class_item()?;
            match (start, end) {
                (_, Item::Type | Item::Posix) => return err("char-class value at end of range"),
                (Item::Char(a), Item::Char(b)) if a > b => return err("empty range in char class"),
                (Item::Char(_), Item::Char(_)) => {}
                _ => return Err(Stop::Unknown),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Unmodelled, check};

    // Expected messages from Ruby 4.0 `Regexp.new(source)` (Onigmo).
    #[test]
    fn onigmo_messages() {
        let cases: &[(&str, Option<&str>)] = &[
            (r"(?<n>a)\k<m>", Some("undefined name <m> reference")),
            (r"(?<n>a)\g<m>", Some("undefined name <m> reference")),
            (r"\k<1>", Some("invalid backref number/name")),
            (r"\1", Some("invalid backref number/name")),
            (r"(a)\2", Some("invalid backref number/name")),
            (r"\2(a)", Some("invalid backref number/name")),
            (r"\1(a)", None),
            (r"(a)\1", None),
            (r"(?<n>a)\1", Some("numbered backref/call is not allowed. (use name)")),
            (r"(?<n>a)\g<1>", Some("numbered backref/call is not allowed. (use name)")),
            (r"(a)\k<-1>", None),
            (r"(a)\k<-2>", Some("invalid backref number/name")),
            (r"(a)\g<2>", Some("undefined group <2> reference")),
            (r"\g<n>(?<n>a)", None),
            (r"\k<n>(?<n>a)", Some("undefined name <n> reference")),
            (r"(?<n>a)\k<n+1>", None),
            (r"\k<n-1>", Some("undefined name <n> reference")),
            (r"(?<n>a)(?<n>b)\k<n>", None),
            (r"(?'n'a)\k'm'", Some("undefined name <m> reference")),
            (r"(?<>a)", Some("group name is empty")),
            (r"\k<>", Some("group name is empty")),
            ("a{3,2}", Some("upper is smaller than lower in repeat range")),
            ("a{03,2}", Some("upper is smaller than lower in repeat range")),
            ("{3,2}", Some("upper is smaller than lower in repeat range")),
            ("a{100001}", Some("too big number for repeat range")),
            ("a{,100001}", Some("too big number for repeat range")),
            ("a{100000}", None),
            ("a{,}", None),
            ("a{3, 2}", None),
            ("a{2,3", None),
            ("(?#a{3,2})", None),
            (r"\1a{3,2}", Some("upper is smaller than lower in repeat range")),
            (r"a{3,2}\k<n>", Some("upper is smaller than lower in repeat range")),
            ("[b-a]", Some("empty range in char class")),
            ("[a-a]", None),
            (r"[\x62-a]", Some("empty range in char class")),
            (r"[\n-\t]", Some("empty range in char class")),
            (r"[\142-a]", Some("empty range in char class")),
            (r"[\u{62}-a]", Some("empty range in char class")),
            (r"[a-\]]", Some("empty range in char class")),
            (r"[\e-\a]", Some("empty range in char class")),
            ("[a&&b-a]", Some("empty range in char class")),
            (r"[a-\d]", Some("char-class value at end of range")),
            (r"[\d-a]", Some("unmatched range specifier in char-class")),
            (r"[\d-]", None),
            ("[a-z-0]", None),
            ("[!--]", None),
            ("[--a]", None),
            ("[a-[b]]", None),
            (r"[\[-a]", None),
            ("[[:foo:]]", Some("invalid POSIX bracket type")),
            ("[[:^foo:]]", Some("invalid POSIX bracket type")),
            ("[[:alpha:]]", None),
            ("[:foo:]", None),
            ("[[:alpha:]-a]", Some("unmatched range specifier in char-class")),
            ("[a-[:alpha:]]", Some("char-class value at end of range")),
            ("(?<=a+)b", Some("invalid pattern in look-behind")),
            ("(?<=a?)b", Some("invalid pattern in look-behind")),
            ("(?<=a{1,2})b", Some("invalid pattern in look-behind")),
            ("(?<=a{2})b", None),
            ("(?<=a|bc)b", None),
            ("(?<=a|b+)", Some("invalid pattern in look-behind")),
            ("(?<=a(?=b))", Some("invalid pattern in look-behind")),
            ("(?<=(?>a))", Some("invalid pattern in look-behind")),
            (r"(a)(?<=\1)", Some("invalid pattern in look-behind")),
            (r"(?<=a\z)", Some("invalid pattern in look-behind")),
            (r"(?<=\d)", None),
            ("(?<=(?i:ab))", None),
            ("(?<=(?<n>a))", None),
            ("(?<=a+)[b-a]", Some("empty range in char class")),
            ("(?<n>a)\\1a{3,2}", Some("upper is smaller than lower in repeat range")),
            ("a{3,2}[b-a]", Some("upper is smaller than lower in repeat range")),
            ("[b-a]a{3,2}", Some("empty range in char class")),
            (r"\p{Alpha}+(?:\.\d+)*", None),
            ("(?<!(a))b", Some("invalid pattern in look-behind")),
            ("(?<!(?<n>a))", Some("invalid pattern in look-behind")),
            ("(?<!a|(b))", Some("invalid pattern in look-behind")),
            ("(?<!(?:(a)))", Some("invalid pattern in look-behind")),
            ("(?<!(?<=(a)))", Some("invalid pattern in look-behind")),
            ("(?<=(?<!(a)))", Some("invalid pattern in look-behind")),
            ("(?<!(?:a))", None),
            ("(?<!(?i:a))", None),
            ("(?<!a)(b)", None),
            ("(?<!a|bc)", None),
            (r"(a)\k<+1>", Some("undefined name <+1> reference")),
            (r"(a)\k<+0>", Some("undefined name <+0> reference")),
            (r"\k<+1>(?<n>a)", Some("undefined name <+1> reference")),
            (r"(a)\k<+1>\k<m>", Some("undefined name <+1> reference")),
            (r"(a)\k<m>\k<+1>", Some("undefined name <m> reference")),
            (r"(a)\k<-1>\k<+1>", Some("undefined name <+1> reference")),
            (r"\p{Alpha}[b-a]", Some("empty range in char class")),
            (r"\p{ L u }[b-a]", Some("empty range in char class")),
            (r"\p{^Alpha}[b-a]", Some("empty range in char class")),
            (r"\P{In_Basic_Latin}[b-a]", Some("empty range in char class")),
            (r"[\p{Lu}-a]", Some("unmatched range specifier in char-class")),
            (r"\p{}", Some("invalid character property name {}")),
            (r"\p{^}", Some("invalid character property name {}")),
            ("[a-z", Some("premature end of char-class")),
            ("[", Some("premature end of char-class")),
            ("[^", Some("premature end of char-class")),
            ("[a-", Some("premature end of char-class")),
            ("[a&&", Some("premature end of char-class")),
            ("[a[b]", Some("premature end of char-class")),
            (r"[a\]", Some("premature end of char-class")),
            ("([a)", Some("premature end of char-class")),
            ("[[:alpha:]", Some("premature end of char-class")),
            ("[[:a]", Some("premature end of char-class")),
            ("[[:a]]", None),
            ("[[]]", Some("premature end of char-class")),
            ("[]", Some("empty char-class")),
            ("[^]", Some("empty char-class")),
            (r"[]\]", Some("premature end of char-class")),
            ("[[:]", Some("premature end of char-class")),
            (r"[\w-", Some("unmatched range specifier in char-class")),
            ("[a-&&b]", None),
            (r"(?#\))", None),
            (r"(?#\)", Some("end pattern in group")),
            ("a(?#b)*", None),
            ("(?#b)*", Some("target of repeat operator is not specified")),
            ("a(?i)*", Some("target of repeat operator is not specified")),
            ("{2}", Some("target of repeat operator is not specified")),
            ("{", None),
            (r"\1\g<n>", Some("undefined name <n> reference")),
            ("[]a]", None),
            ("[^]a]", None),
            ("[]-a]", None),
            ("[a&&]", None),
            ("a)", Some("unmatched close parenthesis")),
            ("(a))[b", Some("unmatched close parenthesis")),
            (r"\1)", Some("unmatched close parenthesis")),
            ("(?<=a+))", Some("unmatched close parenthesis")),
            (r"\[a)", Some("unmatched close parenthesis")),
            (r"[)]\)", None),
            ("(a", Some("end pattern with unmatched parenthesis")),
            ("(?#a", Some("end pattern in group")),
            ("(?<a", Some("invalid group name <a>")),
            (r"\k<", Some("group name is empty")),
            ("a|*", Some("target of repeat operator is not specified")),
            ("a{*", None),
            (r"\A[\w.-]+@[a-z\d-]+\z", None),
            (r"^(\d+)-(\d+)$", None),
        ];
        for (src, want) in cases {
            assert_eq!(check(src, false, false), Ok(want.map(String::from)), "{src}");
        }
        // Onigmo rejects the name, which this scanner does not know.
        for src in [r"\p{Foo}[b-a]", r"[\p{Foo}-a]"] {
            assert_eq!(check(src, false, false), Err(Unmodelled), "{src}");
        }
        // Too deep to recurse into.
        for open in ["(", "["] {
            assert_eq!(check(&open.repeat(100_000), false, false), Err(Unmodelled), "{open}");
        }
    }

    #[test]
    fn line_continuations() {
        assert_eq!(super::without_continuations("a\\\nb\\\\\nc\\"), "ab\\\\\nc\\");
    }

    /// Recorded with `Regexp.new` through RuboCop 1.93.0.
    #[test]
    fn invalid_byte_escapes() {
        let (short, invalid) = (Some("too short escaped multibyte character"), Some("invalid multibyte escape"));
        for (source, flags, expected) in [
            (r"[\xdfz]+", "", short),
            (r"\x9F", "", invalid),
            (r"\xC3\xA9|\303\251|\xF0\x9F\x98\x80", "", None),
            (r"\xff", "n", None),
            (r"\xff", "u", invalid),
            (r"\xC3\n", "", invalid),
            (r"\xC3\\", "", invalid),
            (r"\xC3", "", short),
            (r"\xC3é", "", short),
            (r"\377", "", invalid),
            (r"(a)\1\0\x41", "", None),
            (r"\xE2\x82\x41", "", invalid),
            (r"\xE2\x82\/", "", short),
            (r"\xE2\x82\d", "", Some("unexpected escape sequence")),
            (r"\xED\xA0\x80", "", invalid),
            (r"(?#\xC3)a", "", None),
            (r"(?#\))\xff", "", invalid),
            (r"(?#\xC3", "", short),
            (r"a # \xC3", "x", None),
            (r"a [#\xC3]", "x", short),
            (r"\\xff", "", None),
            (r"\p{Foo}\xff", "", invalid),
            (r"(?i)\xff", "", invalid),
        ] {
            let message = super::check_literal(source, flags, "").unwrap_or(None);
            assert_eq!(message.as_deref(), expected, "/{source}/{flags}");
        }
    }

    #[test]
    fn onigmo_messages_with_the_x_flag() {
        let cases: &[(&str, Option<&str>)] = &[
            ("a # )", None),
            ("a # )\n)", Some("unmatched close parenthesis")),
            ("a {3,2}", Some("upper is smaller than lower in repeat range")),
            ("a # {3,2}\n", None),
            ("[ # ]", None),
            ("[ # )", Some("premature end of char-class")),
            (r"a \# )", Some("unmatched close parenthesis")),
            ("a | *", Some("target of repeat operator is not specified")),
            ("a *", None),
            ("(?#a", Some("invalid conditional pattern")),
        ];
        for (src, want) in cases {
            assert_eq!(check(src, true, false), Ok(want.map(String::from)), "{src}");
        }
    }

    #[test]
    fn a_binary_regexp_has_only_the_posix_property_names() {
        let message = |src| check(src, false, true).unwrap();
        assert_eq!(message(r"\p{L}").as_deref(), Some("invalid character property name {L}"));
        assert_eq!(message(r"[\p{Alnum}\p{^M}]").as_deref(), Some("invalid character property name {M}"));
        assert_eq!(message(r"\p{Upper}\p{Word}\p{ASCII}"), None);
    }
}
