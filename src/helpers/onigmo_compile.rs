//! Onigmo compile errors (`Regexp.new`) for a static regexp literal. The parser gem's builder
//! (`static_regexp`) and the Prism translation both compile every static regexp, so RuboCop
//! reports these as Lint/Syntax at every target.
//!
//! A port of the parts of Ruby 4.0 that can fail: re.c's escape preprocessing (`Preprocess`), and
//! Onigmo's tokenizer and parser (regparse.c) and tree checks (regcomp.c) under Ruby's syntax
//! (`Compile`). Messages and their order are Onigmo's. The methods keep the C functions' order of
//! checks; `onigmo_cases.txt` has what `Regexp.new` said about random patterns.

use std::collections::HashMap;
use std::sync::LazyLock;

/// Groups or classes nested deeper than the scanner recurses.
#[derive(Debug, PartialEq)]
pub struct Unmodelled;

/// How deep groups and classes may nest (`Regexp.new` allows 4096).
const MAX_DEPTH: usize = 500;

/// How deep the tree and the walks through group calls may go, how many nodes the walks may visit
/// (calls repeat a group's walk, exponentially when nested) and how many calls a pattern may have.
/// Beyond them the pattern is `Unmodelled`.
const MAX_WALK: usize = 4 * MAX_DEPTH;
const MAX_STEPS: usize = 200_000;
const MAX_CALLS: usize = 1000;

/// The encoding of the pattern Ruby compiles.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Enc {
    Utf8,
    Binary,
    /// An `/e` regexp.
    EucJp,
    /// An `/s` regexp.
    Windows31J,
}

/// A byte of the source that is no UTF-8, among the character codes.
const INVALID: u32 = 1 << 31;

/// Lexer#extend_string_escaped: a regexp literal's content as the parser gem's lexer has it for
/// `target`. Line continuations go, so does the backslash of an escaped delimiter that means nothing in a
/// regexp, and from 3.1 a control or meta escape is its byte.
pub fn lexed_source(content: &str, opening: &str, target: f64) -> Vec<u8> {
    let start = opening.chars().next_back().unwrap_or('/');
    let end = match start {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        '<' => '>',
        c => c,
    };
    let mut out = Vec::with_capacity(content.len());
    let mut rest = content;
    while let Some(at) = rest.find('\\') {
        out.extend(&rest.as_bytes()[..at]);
        let escape = &rest[at + 1..];
        let Some(c) = escape.chars().next() else {
            rest = &rest[at..];
            break;
        };
        let mut len = c.len_utf8();
        match c {
            '\n' => {}
            'c' | 'C' | 'M' if target >= 3.1 && let Some((byte, n)) = escape_value(escape) => {
                out.push(byte);
                len = n;
            }
            c if (c == start || c == end) && !"\\$()*+.<>?[]^{|}".contains(c) => out.extend(&escape.as_bytes()[..len]),
            _ => out.extend(&rest.as_bytes()[at..at + 1 + len]),
        }
        rest = &escape[len..];
    }
    out.extend(rest.as_bytes());
    out
}

/// The byte of the control or meta escape after a backslash (`M-\C-a`), and its length: the
/// `escape` machine of the parser gem's lexer, which reads at most one of each. None: it fails.
fn escape_value(s: &str) -> Option<(u8, usize)> {
    let newline = |i: usize| if s[i..].starts_with("\\\n") { i + 2 } else { i };
    let (mut control, mut meta) = (!s.starts_with('M'), s.starts_with('M'));
    let mut i = if s.starts_with('c') {
        1
    } else if s.starts_with("C-") || s.starts_with("M-") {
        2
    } else {
        return None;
    };
    i = newline(i);
    let rest = &s[i..];
    if control && rest.starts_with("\\M-") || meta && rest.starts_with("\\C-") {
        i = newline(i + 3);
        (control, meta) = (true, true);
    } else if meta && rest.starts_with("\\c") {
        i = newline(i + 2);
        control = true;
    }
    let mut chars = s[i..].chars();
    let first = chars.next()?;
    let mut len = first.len_utf8();
    let mut code = u32::from(first);
    let question = control && first == '?';
    if question {
        code = 0x7f;
    } else if first == '\\' {
        let c = chars.next()?;
        len += c.len_utf8();
        let digits = s.as_bytes()[i + len..].iter().take(2).take_while(|b| b.is_ascii_hexdigit()).count();
        if c == 'x' && digits > 0 {
            code = u32::from_str_radix(&s[i + 2..i + 2 + digits], 16).ok()?;
            len += digits;
        } else {
            let named = b"n\nt\tr\rf\x0cv\x0ba\x07b\x08e\x1bs 0\0".chunks(2).find(|p| char::from(p[0]) == c);
            code = named.map_or(u32::from(c), |p| p[1].into());
        }
    }
    if control && !question {
        code &= 0x9f;
    }
    if meta {
        code |= 0x80;
    }
    Some((u8::try_from(code).ok()?, i + len))
}

/// What Builders::Default#static_regexp raises for a regexp literal with `flags` (`binary`: in a
/// binary file, else `source` is meant as UTF-8): the whole message (`<error>: /source/`), or None when the regexp compiles.
pub fn check_literal(source: &[u8], flags: &str, binary: bool) -> Result<Option<String>, Unmodelled> {
    let extended = flags.contains('x');
    let enc = if flags.contains('u') {
        Enc::Utf8
    } else if flags.contains('e') {
        Enc::EucJp
    } else if flags.contains('s') {
        Enc::Windows31J
    } else if binary || flags.contains('n') {
        Enc::Binary
    } else {
        Enc::Utf8
    };
    let pattern = match encode(source, binary, enc) {
        Ok(pattern) => pattern,
        Err(message) => return Ok(Some(message)),
    };
    let message = compile(&pattern, extended, enc)?;
    Ok(message.map(|m| format!("{m}: /{}/{}", describe(&pattern, enc), if extended { "x" } else { "" })))
}

/// Whether Onigmo compiles the UTF-8 pattern `source`: its error message (without the
/// `: /source/` suffix), or None when it does.
pub fn check(source: &str, extended: bool) -> Result<Option<String>, Unmodelled> {
    compile(&source.chars().map(u32::from).collect::<Vec<_>>(), extended, Enc::Utf8)
}

/// `source.encode(enc)` as character codes, or the message of Ruby's UndefinedConversionError.
/// `binary`: the file is a binary one, so `source` holds bytes.
fn encode(source: &[u8], binary: bool, enc: Enc) -> Result<Vec<u32>, String> {
    let name = match enc {
        Enc::EucJp => "EUC-JP",
        Enc::Windows31J => "Windows-31J",
        Enc::Utf8 => "UTF-8",
        Enc::Binary => "ASCII-8BIT",
    };
    if binary {
        return match source.iter().find(|b| !b.is_ascii()) {
            Some(b) if enc == Enc::Utf8 => Err(format!("\"\\x{b:02X}\" from ASCII-8BIT to UTF-8")),
            Some(b) if enc != Enc::Binary => {
                Err(format!("\"\\x{b:02X}\" to UTF-8 in conversion from ASCII-8BIT to UTF-8 to {name}"))
            }
            _ => Ok(source.iter().copied().map(u32::from).collect()),
        };
    }
    let undefined = |c: char| format!("U+{:04X} from UTF-8 to {name}", u32::from(c));
    let mut out = Vec::with_capacity(source.len());
    for chunk in source.utf8_chunks() {
        for c in chunk.valid().chars() {
            out.push(match enc {
                _ if c.is_ascii() => u32::from(c),
                Enc::Utf8 => u32::from(c),
                Enc::Binary => return Err(undefined(c)),
                _ => crate::encoding::find(name).and_then(|e| e.encode(c)).ok_or_else(|| undefined(c))?,
            });
        }
        out.extend(chunk.invalid().iter().map(|b| INVALID | u32::from(*b)));
    }
    Ok(out)
}

/// The pattern as Ruby's RegexpError message shows it (rb_reg_expr_str), in a UTF-8 locale: as
/// written, or when it has a `/`, a control character or (not UTF-8) a non-ASCII character, with
/// `/` escaped, and non-ASCII and control characters as `\u` or `\x` escapes.
fn describe(pattern: &[u32], enc: Enc) -> String {
    let ascii = |c: u32| u8::try_from(c).ok().filter(u8::is_ascii).map(char::from);
    let plain = |c: &u32| ascii(*c).map_or(enc == Enc::Utf8 && *c < INVALID, |c| c != '/' && !c.is_ascii_control());
    if pattern.iter().all(plain) {
        return pattern.iter().filter_map(|c| char::from_u32(*c)).collect();
    }
    let mut out = String::new();
    let mut codes = pattern.iter().copied();
    while let Some(c) = codes.next() {
        match ascii(c) {
            Some('\\') => {
                out.push('\\');
                match codes.next() {
                    Some(next) if next < 0x80 || enc == Enc::Utf8 => out.extend(char::from_u32(next)),
                    // Its raw bytes, no UTF-8.
                    Some(next) => out.extend(next.to_be_bytes().iter().skip_while(|b| **b == 0).map(|_| '\u{fffd}')),
                    None => {}
                }
            }
            Some('/') => out.push_str("\\/"),
            Some(c @ (' '..='~' | '\t'..='\r')) => out.push(c),
            None if c >= INVALID => out.push_str(&format!("\\x{:02X}", c ^ INVALID)),
            None if enc == Enc::Utf8 && c <= 0xffff => out.push_str(&format!("\\u{c:04X}")),
            None if enc == Enc::Utf8 => out.push_str(&format!("\\u{{{c:X}}}")),
            None if c > 0xff => out.push_str(&format!("\\x{{{c:X}}}")),
            _ => out.push_str(&format!("\\x{c:02X}")),
        }
    }
    out
}

fn compile(pattern: &[u32], extended: bool, enc: Enc) -> Result<Option<String>, Unmodelled> {
    let mut pre = Preprocess { s: pattern, i: 0, enc, fixed: None, property: false, out: Vec::new(), depth: 0 };
    match pre.scan(extended, false) {
        Err(Stop::Error(m)) => return Ok(Some(m)),
        Err(Stop::Unknown) => return Err(Unmodelled),
        Ok(()) => {}
    }
    let enc = pre.fixed.or(pre.property.then_some(enc));
    let opt = Options { extended, icase: false, ascii: true, posix_all: true };
    let mut c = Compile { p: pre.out, enc, opt, groups: vec![None], ..Compile::default() };
    let result = c.run();
    if c.exceeded {
        return Err(Unmodelled);
    }
    match result {
        Err(Stop::Error(m)) => Ok(Some(m)),
        Err(Stop::Unknown) => Err(Unmodelled),
        Ok(()) => Ok(None),
    }
}

enum Stop {
    Error(String),
    Unknown,
}

type R<T> = Result<T, Stop>;

fn err<T>(m: &str) -> R<T> {
    Err(Stop::Error(m.into()))
}

/// `code` is the ASCII character `c`.
fn is(code: Option<u32>, c: char) -> bool {
    code == Some(c as u32)
}

fn digit(code: u32, radix: u32) -> Option<u32> {
    char::from_u32(code).filter(char::is_ascii)?.to_digit(radix)
}

/// re.c's unescape_nonascii: byte and `\u` escapes become characters, comments go.
struct Preprocess<'a> {
    s: &'a [u32],
    i: usize,
    enc: Enc,
    /// The encoding a non-ASCII character fixed (`encp`).
    fixed: Option<Enc>,
    property: bool,
    out: Vec<u32>,
    depth: usize,
}

impl Preprocess<'_> {
    fn at(&self, i: usize) -> Option<u32> {
        self.s.get(i).copied()
    }

    fn push(&mut self, s: &str) {
        self.out.extend(s.chars().map(u32::from));
    }

    fn fix(&mut self, enc: Enc, message: &str) -> R<()> {
        if *self.fixed.get_or_insert(enc) == enc { Ok(()) } else { err(message) }
    }

    fn utf8_comment(&mut self, c: u32) {
        if c >= 0x80 && self.enc == Enc::Utf8 {
            self.fixed.get_or_insert(Enc::Utf8);
        }
    }

    /// `nested`: up to the `)` of a group that changes the `x` option.
    fn scan(&mut self, mut extended: bool, nested: bool) -> R<()> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(Stop::Unknown);
        }
        let mut classes = 0usize;
        let mut parens = 1usize;
        while let Some(c) = self.at(self.i) {
            self.i += 1;
            if c >= INVALID {
                return err("invalid multibyte character");
            }
            if c >= 0x80 {
                self.out.push(c);
                self.fix(self.enc, "non ASCII character in UTF-8 regexp")?;
                continue;
            }
            match char::from_u32(c).unwrap() {
                '\\' => self.escape()?,
                '#' if extended && classes == 0 => {
                    while let Some(c) = self.at(self.i) {
                        self.i += 1;
                        if is(Some(c), '\n') {
                            break;
                        }
                        self.utf8_comment(c);
                    }
                }
                '[' => {
                    classes += 1;
                    self.out.push(c);
                }
                ']' => {
                    classes = classes.saturating_sub(1);
                    self.out.push(c);
                }
                ')' => {
                    self.out.push(c);
                    if classes == 0 && nested {
                        parens -= 1;
                        if parens == 0 {
                            break;
                        }
                    }
                }
                '(' if classes == 0 && is(self.at(self.i), '?') && is(self.at(self.i + 1), '#') => {
                    let start = self.i;
                    let mut open = true;
                    while open && let Some(c) = self.at(self.i) {
                        self.i += 1;
                        self.utf8_comment(c);
                        if is(Some(c), '\\') {
                            if self.i == self.s.len() {
                                return err("invalid multibyte character");
                            }
                            self.i += 1;
                        }
                        open = !is(Some(c), ')');
                    }
                    if open {
                        self.i = start;
                        self.out.push(c);
                    }
                }
                '(' if classes == 0 && is(self.at(self.i), '?') && self.i + 1 < self.s.len() => {
                    parens += usize::from(nested);
                    self.out.push(c);
                    if let Some((extend, rest)) = self.extend_option().filter(|(e, _)| *e != extended) {
                        if rest {
                            extended = extend;
                        } else {
                            // The group's own `)` is read there.
                            self.scan(extend, true)?;
                            parens -= usize::from(nested);
                        }
                    }
                }
                '(' => {
                    parens += usize::from(classes == 0 && nested);
                    self.out.push(c);
                }
                _ => self.out.push(c),
            }
        }
        self.depth -= 1;
        Ok(())
    }

    /// The `x` option `(?..` at `i` sets, and whether it is for the rest of the group (`(?x)`).
    fn extend_option(&self) -> Option<(bool, bool)> {
        let (mut invert, mut extend) = (false, None);
        for c in &self.s[self.i + 1..] {
            match char::from_u32(*c)? {
                'x' => extend = Some(!invert),
                '-' => invert = true,
                c @ (':' | ')') => return Some((extend?, c == ')')),
                'i' | 'm' | 'a' | 'd' | 'u' => {}
                _ => return None,
            }
        }
        None
    }

    fn escape(&mut self) -> R<()> {
        let Some(c) = self.at(self.i) else { return err("too short escape sequence") };
        self.i += 1;
        if c >= INVALID {
            return err("invalid multibyte character");
        }
        if c >= 0x80 && self.enc != Enc::Binary && (self.enc != Enc::Windows31J || c > 0xff) {
            self.out.extend(['\\' as u32, c]);
            return self.fix(self.enc, "non ASCII character in UTF-8 regexp");
        }
        match char::from_u32(c).unwrap() {
            '1'..='7' if self.number(self.i - 1, 3, 8).0 <= 0o177 => {}
            '0'..='7' | 'x' | 'c' | 'C' | 'M' => {
                self.i -= 2;
                return self.bytes();
            }
            'u' if is(self.at(self.i), '{') => {
                self.i += 1;
                return self.unicode_list();
            }
            'u' if self.i == self.s.len() => return err("too short escape sequence"),
            'u' => {
                let (code, len) = self.number(self.i, 4, 16);
                if len != 4 {
                    return err("invalid Unicode escape");
                }
                self.i += 4;
                return self.unicode(code);
            }
            'p' | 'P' => self.property |= self.fixed.is_none(),
            _ => {}
        }
        self.out.extend(['\\' as u32, c]);
        Ok(())
    }

    /// Up to `max` digits at `from`: their value and count.
    fn number(&self, from: usize, max: usize, radix: u32) -> (u32, usize) {
        let digits = self.s[from..].iter().take(max).map_while(|c| digit(*c, radix));
        digits.fold((0, 0), |(n, len), d| (n * radix + d, len + 1))
    }

    fn unicode_list(&mut self) -> R<()> {
        let space = |c: u32| matches!(c, 0x20 | 0x09..=0x0d);
        let mut any = false;
        loop {
            while self.at(self.i).is_some_and(space) {
                self.i += 1;
            }
            let len = self.s[self.i..].iter().take_while(|c| digit(**c, 16).is_some()).count();
            if len == 0 {
                break;
            }
            if len > 6 {
                return err("invalid Unicode range");
            }
            let (code, _) = self.number(self.i, 6, 16);
            self.i += len;
            self.unicode(code)?;
            any = true;
        }
        if !any || !is(self.at(self.i), '}') {
            return err("invalid Unicode list");
        }
        self.i += 1;
        Ok(())
    }

    fn unicode(&mut self, code: u32) -> R<()> {
        if char::from_u32(code).is_none() {
            return err("invalid Unicode range");
        }
        if code < 0x80 {
            self.push(&format!("\\x{code:02X}"));
            return Ok(());
        }
        self.out.push(code);
        self.fix(Enc::Utf8, "UTF-8 character in non UTF-8 regexp")
    }

    /// unescape_escaped_nonascii: the escapes of one character's bytes.
    fn bytes(&mut self) -> R<()> {
        let mut bytes = vec![self.byte()?];
        let code = loop {
            match character(self.enc, &bytes) {
                Some(Some(code)) => break code,
                Some(None) => return err("invalid multibyte escape"),
                None => bytes.push(self.byte()?),
            }
        };
        if bytes[0] < 0x80 {
            self.push(&format!("\\x{code:02X}"));
            return Ok(());
        }
        self.out.push(code);
        self.fix(self.enc, "escaped non ASCII character in UTF-8 regexp")
    }

    /// read_escaped_byte
    fn byte(&mut self) -> R<u8> {
        if !is(self.at(self.i), '\\') {
            return err("too short escaped multibyte character");
        }
        self.i += 1;
        let (mut meta, mut control) = (false, false);
        let code = loop {
            let Some(c) = self.at(self.i) else { return err("too short escape sequence") };
            self.i += 1;
            let prefix = match char::from_u32(c).unwrap_or('\u{fffd}') {
                '\\' => break c,
                'n' => break 0x0a,
                't' => break 0x09,
                'r' => break 0x0d,
                'f' => break 0x0c,
                'v' => break 0x0b,
                'a' => break 0x07,
                'e' => break 0x1b,
                '0'..='7' => {
                    let (code, len) = self.number(self.i - 1, 3, 8);
                    self.i += len - 1;
                    break code;
                }
                'x' => {
                    let (code, len) = self.number(self.i, 2, 16);
                    if len == 0 {
                        return err("invalid hex escape");
                    }
                    self.i += len;
                    break code;
                }
                'M' => {
                    if std::mem::replace(&mut meta, true) {
                        return err("duplicate meta escape");
                    }
                    if self.i + 1 >= self.s.len() || !is(self.at(self.i), '-') {
                        return err("too short meta escape");
                    }
                    self.i += 1;
                    "too short meta escape"
                }
                c @ ('C' | 'c') => {
                    if c == 'C' {
                        if !is(self.at(self.i), '-') {
                            return err("too short control escape");
                        }
                        self.i += 1;
                    }
                    if std::mem::replace(&mut control, true) {
                        return err("duplicate control escape");
                    }
                    "too short control escape"
                }
                _ => return err("unexpected escape sequence"),
            };
            match self.at(self.i) {
                Some(c) if c < 0x80 => {
                    self.i += 1;
                    if !is(Some(c), '\\') {
                        break c;
                    }
                }
                _ => return err(prefix),
            }
        };
        let Ok(mut code) = u8::try_from(code) else { return err("invalid escape code") };
        if control {
            code &= 0x1f;
        }
        Ok(if meta { code | 0x80 } else { code })
    }
}

/// The character `bytes` are in `enc`: its code, Some(None) when invalid, None when it needs more.
fn character(enc: Enc, bytes: &[u8]) -> Option<Option<u32>> {
    let joined = bytes.iter().fold(0, |n, b| n << 8 | u32::from(*b));
    let (valid, len) = match (enc, bytes[0]) {
        (Enc::Utf8, _) => {
            return match std::str::from_utf8(bytes) {
                Ok(s) => Some(s.chars().next().map(u32::from)),
                Err(e) => e.error_len().map(|_| None),
            };
        }
        (Enc::Binary, _) | (_, 0..=0x7f) | (Enc::Windows31J, 0xa1..=0xdf) => (true, 1),
        (Enc::EucJp, b) => (
            matches!(b, 0x8e | 0x8f | 0xa1..=0xfe) && bytes[1..].iter().all(|b| (0xa1..=0xfe).contains(b)),
            if b == 0x8f { 3 } else { 2 },
        ),
        (Enc::Windows31J, b) => (
            matches!(b, 0x81..=0x9f | 0xe0..=0xfc) && bytes[1..].iter().all(|b| matches!(b, 0x40..=0x7e | 0x80..=0xfc)),
            2,
        ),
    };
    if !valid { Some(None) } else { (bytes.len() == len).then_some(Some(joined)) }
}

const POSIX: [&str; 14] = [
    "alnum", "alpha", "blank", "cntrl", "digit", "graph", "lower", "print", "punct", "space", "upper", "xdigit", "ascii",
    "word",
];

/// The characters whose case folding is several characters (`ß`), and the `\p{..}` names Onigmo
/// knows (folded as it folds them), each with which of those characters it holds, one bit each.
static PROPERTIES: LazyLock<(Vec<u32>, HashMap<&str, u128>)> = LazyLock::new(|| {
    let mut lines = include_str!("onigmo_properties.txt").lines();
    let characters = lines.next().unwrap()[2..].split(' ').map(|c| u32::from_str_radix(c, 16).unwrap()).collect();
    let names = lines.map(|l| l.split_once(' ').map_or((l, 0), |(n, m)| (n, u128::from_str_radix(m, 16).unwrap())));
    (characters, names.collect())
});

fn property(name: &str) -> u128 {
    PROPERTIES.1.get(name).copied().unwrap_or(0)
}

#[derive(Clone, Copy, Default)]
struct Options {
    extended: bool,
    icase: bool,
    /// `\w`, `\d`, `\s` are ASCII (not under `(?u)`).
    ascii: bool,
    /// `[[:alpha:]]` is not only ASCII (as under `(?a)`).
    posix_all: bool,
}

#[derive(Clone, PartialEq, Default)]
enum Tok {
    #[default]
    End,
    /// A character, `.`, `\d`.
    Char,
    Alt,
    Open,
    Close,
    Class,
    Property,
    /// `*`, `{1,2}`
    Repeat {
        lower: u32,
        upper: Option<u32>,
        possessive: bool,
    },
    Backref {
        refs: Vec<usize>,
        by_name: bool,
    },
    /// `\g<..>`: where its name is
    Call {
        name: (usize, usize),
        number: i64,
        relative: bool,
    },
    Anchor {
        in_lookbehind: bool,
    },
    /// `\R`, `\X`
    Atomic,
}

/// A token inside `[..]`.
enum ClassTok {
    End,
    Close,
    Char { code: u32, escaped: bool },
    Range,
    /// `\w`, negated: the characters with a multi-character folding it holds.
    Type(u128),
    Property { negated: bool },
    Posix,
    And,
    Open,
}

/// What a class holds: which characters with a multi-character folding, and the one character it
/// has when it has only one.
#[derive(Clone, Copy, Default)]
struct Set {
    folds: u128,
    count: Count,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Count {
    #[default]
    None,
    One(u32),
    Many,
}

impl Set {
    fn add(&mut self, folds: u128, count: Count) {
        self.folds |= folds;
        self.count = match (self.count, count) {
            (Count::None, c) | (c, Count::None) => c,
            (Count::One(a), Count::One(b)) if a == b => Count::One(a),
            _ => Count::Many,
        };
    }

    fn range(&mut self, from: u32, to: u32) {
        let held = PROPERTIES.0.iter().enumerate().filter(|(_, c)| (from..=to).contains(*c));
        let folds = if to < 0x80 { 0 } else { held.fold(0, |m, (i, _)| m | 1 << i) };
        self.add(folds, if from == to { Count::One(from) } else { Count::Many });
    }

    fn and(&mut self, other: Set) {
        self.folds &= other.folds;
        if self.count == Count::Many {
            self.count = other.count;
        }
    }
}

#[derive(Clone)]
enum Node {
    Empty,
    Char,
    List(Vec<usize>),
    Alt(Vec<usize>),
    Repeat { lower: u32, upper: Option<u32>, target: usize },
    Memory { number: usize, named: bool, target: usize },
    Options(usize),
    Atomic(usize),
    Absent(usize),
    Condition { number: usize, by_name: bool, target: usize },
    Look { behind: bool, negative: bool, target: usize },
    Anchor { in_lookbehind: bool },
    Call { name: (usize, usize), number: usize, target: usize },
    /// `open`: its group is still open.
    Backref { refs: Vec<usize>, by_name: bool, open: bool },
}

/// What `Compile::enclose` read.
enum Enclosed {
    Node(usize),
    /// `(?i)`
    Options(Options),
}

/// The length of a look-behind's body.
enum Length {
    Fixed(u64),
    Variable,
    /// The body's alternatives each have a fixed length.
    TopAlternatives,
}

#[derive(PartialEq, Clone, Copy)]
enum Recursion {
    None,
    Exists,
    Infinite,
}

#[derive(Default)]
struct Compile {
    /// The pattern, and the next character's index.
    p: Vec<u32>,
    i: usize,
    /// None: US-ASCII.
    enc: Option<Enc>,
    opt: Options,
    tok: Tok,
    nodes: Vec<Node>,
    /// The depth of each node's tree.
    depths: Vec<usize>,
    /// The current depth of `walk`, the nodes it visited, and whether a limit was passed.
    walking: usize,
    steps: usize,
    exceeded: bool,
    /// Each group's node once it is closed; 0 is the whole pattern (`\g<0>`).
    groups: Vec<Option<usize>>,
    names: Vec<(Vec<u32>, Vec<usize>)>,
    named: usize,
    calls: usize,
    depth: usize,
    /// Where `posix_end` last stopped, and its answer.
    posix_seen: (usize, bool),
    /// Groups a `\g<..>` calls, and those that call themselves.
    called: Vec<usize>,
    recursive: Vec<usize>,
    recursive_calls: Vec<usize>,
    /// The walks' marks (NST_MARK1, NST_MARK2).
    mark1: Vec<usize>,
    mark2: Vec<usize>,
    lengths: HashMap<usize, u64>,
    minimums: HashMap<usize, bool>,
}

impl Compile {
    fn run(&mut self) -> R<()> {
        self.fetch()?;
        let mut root = self.alternation(&Tok::End)?;
        if self.exceeded || self.calls > MAX_CALLS {
            return Err(Stop::Unknown);
        }
        if self.calls > 0 {
            root = self.node(Node::Memory { number: 0, named: false, target: root });
            self.groups[0] = Some(root);
        }
        if self.named > 0 {
            if self.named == self.group_count() {
                self.numbered_references(root)?;
            } else {
                self.drop_unnamed_groups(root)?;
            }
        }
        if self.calls > 0 {
            self.resolve_calls(root)?;
            self.find_recursion(root);
            self.never_ending(root)?;
        }
        self.setup(root)?;
        for node in &self.nodes {
            if let Node::Condition { target, .. } = node
                && matches!(&self.nodes[*target], Node::Alt(a) if a.len() > 2)
            {
                return err("invalid conditional pattern");
            }
        }
        Ok(())
    }

    fn group_count(&self) -> usize {
        self.groups.len() - 1
    }

    fn node(&mut self, node: Node) -> usize {
        self.nodes.push(node);
        let id = self.nodes.len() - 1;
        let depth = 1 + self.children(id).into_iter().map(|c| self.depths[c]).max().unwrap_or(0);
        self.exceeded |= depth > MAX_WALK;
        self.depths.push(depth);
        id
    }

    /// One step of a walk that follows calls; `over` once it goes past a limit.
    fn walk<T>(&mut self, over: T, step: impl FnOnce(&mut Self) -> T) -> T {
        self.steps += 1;
        self.exceeded |= self.steps > MAX_STEPS || self.walking >= MAX_WALK;
        if self.exceeded {
            return over;
        }
        self.walking += 1;
        let result = step(self);
        self.walking -= 1;
        result
    }

    fn peek(&self) -> Option<u32> {
        self.p.get(self.i).copied()
    }

    fn next(&mut self) -> Option<u32> {
        let c = self.peek();
        self.i += usize::from(c.is_some());
        c
    }

    fn eat(&mut self, c: char) -> bool {
        let found = is(self.peek(), c);
        self.i += usize::from(found);
        found
    }

    fn ended(&self) -> bool {
        self.i >= self.p.len()
    }

    /// An error whose message names `p[from..to]`, cut as onig_error_code_to_str cuts it.
    fn named_error<T>(&self, before: &str, (from, to): (usize, usize), after: &str) -> R<T> {
        let mut name: Vec<u8> = match self.enc {
            None | Some(Enc::Utf8) => {
                self.p[from..to].iter().filter_map(|c| char::from_u32(*c)).collect::<String>().into_bytes()
            }
            _ => self.p[from..to].iter().flat_map(|c| c.to_be_bytes().into_iter().skip_while(|b| *b == 0)).collect(),
        };
        if name.len() > 47 {
            name.truncate(47);
            name.extend(b"...");
        }
        let name = String::from_utf8_lossy(&name);
        err(&format!("{before}{name}{after}"))
    }

    /// onig_scan_unsigned_number: None when it overflows.
    fn number(&mut self) -> Option<u32> {
        let mut n = 0u32;
        while let Some(d) = self.peek().and_then(|c| digit(c, 10)) {
            if (i32::MAX as u32 - d) / 10 < n {
                return None;
            }
            n = n * 10 + d;
            self.i += 1;
        }
        Some(n)
    }

    /// The octal digits of an escape, already known to be at most `\177`.
    fn octal(&mut self, max: usize) -> u32 {
        let mut n = 0;
        for _ in 0..max {
            let Some(d) = self.peek().and_then(|c| digit(c, 8)) else { break };
            n = n * 8 + d;
            self.i += 1;
        }
        n
    }

    /// The two digits of a `\x` escape (`Preprocess` wrote them).
    fn hex(&mut self) -> u32 {
        let mut n = 0;
        for _ in 0..2 {
            let Some(d) = self.peek().and_then(|c| digit(c, 16)) else { break };
            n = n * 16 + d;
            self.i += 1;
        }
        n
    }

    /// fetch_token
    fn fetch(&mut self) -> R<()> {
        self.tok = self.token()?;
        Ok(())
    }

    fn token(&mut self) -> R<Tok> {
        loop {
            let Some(c) = self.next() else { return Ok(Tok::End) };
            return Ok(match char::from_u32(c).unwrap_or('\u{fffd}') {
                '\\' => return self.escape(),
                '.' => Tok::Char,
                '*' => self.repeat(0, None),
                '+' => self.repeat(1, None),
                '?' => self.repeat(0, Some(1)),
                '{' => return Ok(self.interval()?.unwrap_or(Tok::Char)),
                '|' => Tok::Alt,
                '(' if is(self.peek(), '?') && is(self.p.get(self.i + 1).copied(), '#') => {
                    self.i += 2;
                    loop {
                        match self.next() {
                            None => return err("end pattern in group"),
                            Some(c) if is(Some(c), '\\') => _ = self.next(),
                            Some(c) if is(Some(c), ')') => break,
                            _ => {}
                        }
                    }
                    continue;
                }
                '(' => Tok::Open,
                ')' => Tok::Close,
                '^' | '$' => Tok::Anchor { in_lookbehind: true },
                '[' => Tok::Class,
                '#' if self.opt.extended => {
                    while self.next().is_some_and(|c| !is(Some(c), '\n')) {}
                    continue;
                }
                ' ' | '\t' | '\n' | '\r' | '\x0c' if self.opt.extended => continue,
                _ => Tok::Char,
            });
        }
    }

    fn repeat(&mut self, lower: u32, upper: Option<u32>) -> Tok {
        let possessive = !self.eat('?') && self.eat('+');
        Tok::Repeat { lower, upper, possessive }
    }

    /// fetch_range_quantifier after its `{`: None when the brace is a literal.
    fn interval(&mut self) -> R<Option<Tok>> {
        let start = self.i;
        let bound = |c: &mut Self| match c.number() {
            Some(n) if n <= 100_000 => Ok(n),
            _ => err("too big number for repeat range"),
        };
        let lower = bound(self)?;
        let no_lower = self.i == start;
        let (mut upper, mut fixed) = (Some(lower), true);
        if self.eat(',') {
            fixed = false;
            let from = self.i;
            upper = Some(bound(self)?);
            if self.i == from {
                upper = None;
            }
        }
        if (no_lower && (fixed || upper.is_none())) || !self.eat('}') {
            self.i = start;
            return Ok(None);
        }
        if upper.is_some_and(|u| lower > u) {
            return err("upper is smaller than lower in repeat range");
        }
        if !fixed {
            self.eat('?');
        }
        Ok(Some(Tok::Repeat { lower, upper, possessive: false }))
    }

    fn escape(&mut self) -> R<Tok> {
        let Some(c) = self.next() else { return err("end pattern at escape") };
        Ok(match char::from_u32(c).unwrap_or('\u{fffd}') {
            'b' | 'B' | 'A' | 'G' | 'K' => Tok::Anchor { in_lookbehind: true },
            'Z' | 'z' => Tok::Anchor { in_lookbehind: false },
            'R' | 'X' => Tok::Atomic,
            'x' => {
                self.hex();
                Tok::Char
            }
            c @ '1'..='9' => {
                self.i -= 1;
                let start = self.i;
                if let Some(n) = self.number().map(|n| n as usize)
                    && n <= 1000
                    && (n <= self.group_count() || n <= 9)
                {
                    return Ok(Tok::Backref { refs: vec![n], by_name: false });
                }
                self.i = start;
                if c >= '8' {
                    self.i += 1;
                } else {
                    self.octal(3);
                }
                Tok::Char
            }
            '0' => {
                self.octal(2);
                Tok::Char
            }
            'k' if is(self.peek(), '<') || is(self.peek(), '\'') => {
                let open = self.next();
                return self.named_backref(open);
            }
            'g' if is(self.peek(), '<') || is(self.peek(), '\'') => {
                let close = if is(self.next(), '<') { '>' } else { '\'' };
                let mut relative = false;
                if self.eat('0') {
                    if self.eat(close) {
                        return Ok(Tok::Call { name: (self.i, self.i), number: 0, relative });
                    }
                } else {
                    relative = self.eat('+');
                }
                let from = self.i;
                let (to, number) = self.name(close, true)?;
                // An unnumbered call (-1 in C) of a name is told by its non-empty name.
                Tok::Call { name: (from, to), number, relative }
            }
            'p' | 'P' if self.eat('{') => {
                self.eat('^');
                Tok::Property
            }
            _ => Tok::Char,
        })
    }

    /// fetch_name after the opening `<`, `'` or `(`: where the name ends (`i` is after its `close`)
    /// and its number (0 for a name). `reference`: it may be a number.
    fn name(&mut self, close: char, reference: bool) -> R<(usize, i64)> {
        const INVALID: &str = "invalid group name <";
        let from = self.i;
        let Some(mut c) = self.next() else { return err("group name is empty") };
        if is(Some(c), close) {
            return err("group name is empty");
        }
        let terminates = |c: u32| is(Some(c), close) || is(Some(c), ')');
        let negative = is(Some(c), '-');
        let numeric = negative || digit(c, 10).is_some();
        let mut end = self.p.len();
        // Why it is no name.
        let mut bad = (numeric && !reference).then_some(INVALID);
        // A `-` is no number until a digit follows.
        let mut digits = !negative;
        while bad.is_none() && !self.ended() {
            end = self.i;
            c = self.next().unwrap();
            if terminates(c) {
                bad = (numeric && !digits).then_some(INVALID);
                break;
            }
            if numeric {
                digits = digit(c, 10).is_some();
                let word = char::from_u32(c).is_some_and(|c| c.is_alphanumeric() || c == '_');
                bad = (!digits).then_some(if word { INVALID } else { "invalid char in group name <" });
            }
        }
        if let Some(message) = bad {
            while !self.ended() {
                end = self.i;
                if terminates(self.next().unwrap()) {
                    break;
                }
            }
            if self.ended() {
                end = self.p.len();
            }
            return self.named_error(message, (from, end), ">");
        }
        if !is(Some(c), close) {
            return self.named_error(INVALID, (from, self.p.len()), ">");
        }
        if !numeric {
            return Ok((end, 0));
        }
        let after = std::mem::replace(&mut self.i, from + usize::from(negative));
        let number = self.number();
        self.i = after;
        match number {
            None => err("too big number"),
            Some(0) => self.named_error(INVALID, (from, end), ">"),
            Some(n) => Ok((end, if negative { -i64::from(n) } else { i64::from(n) })),
        }
    }

    /// fetch_name_with_level: `name`, `name+n`, `1`, `-1-n`; where the name ends, and its number.
    fn name_with_level(&mut self, close: char) -> R<(usize, i64)> {
        const INVALID: &str = "invalid group name <";
        let from = self.i;
        let all = (from, self.p.len());
        let Some(mut c) = self.next() else { return err("group name is empty") };
        if is(Some(c), close) {
            return err("group name is empty");
        }
        let negative = is(Some(c), '-');
        let mut numeric = negative || digit(c, 10).is_some();
        let mut digits = !negative;
        let mut bad = false;
        let mut end = self.p.len();
        while !self.ended() {
            end = self.i;
            c = self.next().unwrap();
            if is(Some(c), close) || matches!(char::from_u32(c), Some(')' | '+' | '-')) {
                bad |= numeric && !digits;
                break;
            }
            if numeric {
                digits = digit(c, 10).is_some();
                bad |= !digits;
                numeric = digits;
            }
        }
        if bad {
            return self.named_error(INVALID, (from, end), ">");
        }
        if !is(Some(c), close) {
            if !matches!(char::from_u32(c), Some('+' | '-')) {
                return self.named_error(INVALID, all, ">");
            }
            if self.ended() {
                return self.named_error("invalid char in group name <", (from, end), ">");
            }
            if self.peek().and_then(|c| digit(c, 10)).is_none() {
                return self.named_error(INVALID, all, ">");
            }
            if self.number().is_none() {
                return err("too big number");
            }
            if !self.eat(close) {
                return self.named_error(INVALID, all, ">");
            }
        }
        if !numeric {
            return Ok((end, 0));
        }
        let after = std::mem::replace(&mut self.i, from + usize::from(negative));
        let number = self.number();
        self.i = after;
        match number {
            None => err("too big number"),
            Some(0) => self.named_error(INVALID, all, ">"),
            Some(n) => Ok((end, if negative { -i64::from(n) } else { i64::from(n) })),
        }
    }

    /// fetch_named_backref_token after `\k<`.
    fn named_backref(&mut self, open: Option<u32>) -> R<Tok> {
        let from = self.i;
        let (end, number) = self.name_with_level(if is(open, '<') { '>' } else { '\'' })?;
        if number != 0 {
            let number = if number < 0 { self.group_count() as i64 + 1 + number } else { number };
            if number <= 0 {
                return err("invalid backref number/name");
            }
            return Ok(Tok::Backref { refs: vec![number as usize], by_name: false });
        }
        match self.names.iter().find(|(name, _)| *name == self.p[from..end]) {
            Some((_, refs)) => Ok(Tok::Backref { refs: refs.clone(), by_name: true }),
            None => self.named_error("undefined name <", (from, end), "> reference"),
        }
    }

    /// parse_subexp: alternatives up to `term`.
    fn alternation(&mut self, term: &Tok) -> R<usize> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(Stop::Unknown);
        }
        let mut branches = vec![self.branch(term)?];
        while self.tok == Tok::Alt {
            self.fetch()?;
            branches.push(self.branch(term)?);
        }
        if self.tok != *term {
            return err("end pattern with unmatched parenthesis");
        }
        self.depth -= 1;
        Ok(if branches.len() == 1 { branches[0] } else { self.node(Node::Alt(branches)) })
    }

    fn branch(&mut self, term: &Tok) -> R<usize> {
        let mut list = vec![self.expression(term)?];
        while self.tok != Tok::End && self.tok != *term && self.tok != Tok::Alt {
            list.push(self.expression(term)?);
        }
        Ok(if list.len() == 1 { list[0] } else { self.node(Node::List(list)) })
    }

    /// parse_exp
    fn expression(&mut self, term: &Tok) -> R<usize> {
        if self.tok == *term {
            return Ok(self.node(Node::Empty));
        }
        let mut node = match std::mem::take(&mut self.tok) {
            tok @ (Tok::Alt | Tok::End) => {
                self.tok = tok;
                return Ok(self.node(Node::Empty));
            }
            Tok::Open => match self.enclose()? {
                Enclosed::Node(node) => node,
                Enclosed::Options(opt) => {
                    let before = std::mem::replace(&mut self.opt, opt);
                    self.fetch()?;
                    let target = self.alternation(term)?;
                    self.opt = before;
                    return Ok(self.node(Node::Options(target)));
                }
            },
            Tok::Close => return err("unmatched close parenthesis"),
            Tok::Repeat { .. } => return err("target of repeat operator is not specified"),
            Tok::Char => self.node(Node::Char),
            Tok::Atomic => {
                let target = self.node(Node::Char);
                self.node(Node::Atomic(target))
            }
            Tok::Property => {
                let folds = self.property()?;
                self.class_node(folds)
            }
            Tok::Class => {
                let (set, negated) = self.class()?;
                let one = matches!(set.count, Count::One(_));
                self.class_node(if negated || one { 0 } else { set.folds })
            }
            Tok::Anchor { in_lookbehind } => self.node(Node::Anchor { in_lookbehind }),
            Tok::Backref { refs, by_name } => {
                let open = refs.iter().any(|r| matches!(self.groups.get(*r), Some(None)));
                self.node(Node::Backref { refs, by_name, open })
            }
            Tok::Call { name, mut number, relative } => {
                if relative || number < 0 {
                    number += self.group_count() as i64 + 1 - i64::from(number > 0);
                    if number <= 0 {
                        return err("invalid backref number/name");
                    }
                }
                self.calls += 1;
                self.node(Node::Call { name, number: number as usize, target: 0 })
            }
        };
        loop {
            self.fetch()?;
            let Tok::Repeat { lower, upper, possessive } = self.tok else { return Ok(node) };
            if (lower, upper) != (1, Some(1)) {
                node = self.node(Node::Repeat { lower, upper, target: node });
                if possessive {
                    node = self.node(Node::Atomic(node));
                }
            }
        }
    }

    /// A class; under `(?i)` one that holds a character such as `ß` also matches `ss`.
    fn class_node(&mut self, folds: u128) -> usize {
        let one = self.node(Node::Char);
        if folds == 0 || !self.opt.icase || self.enc != Some(Enc::Utf8) {
            return one;
        }
        let several = self.node(Node::List(vec![one, one]));
        self.node(Node::Alt(vec![one, several]))
    }

    /// parse_enclose after its `(`, through its `)`.
    fn enclose(&mut self) -> R<Enclosed> {
        const UNMATCHED: &str = "end pattern with unmatched parenthesis";
        const UNDEFINED: &str = "undefined group option";
        if self.ended() {
            return err(UNMATCHED);
        }
        let make: Box<dyn Fn(usize) -> Node> = if self.eat('?') {
            let Some(c) = self.next() else { return err("end pattern in group") };
            match char::from_u32(c).unwrap_or('\u{fffd}') {
                ':' => {
                    self.fetch()?;
                    return Ok(Enclosed::Node(self.alternation(&Tok::Close)?));
                }
                '=' => Box::new(|target| Node::Look { behind: false, negative: false, target }),
                '!' => Box::new(|target| Node::Look { behind: false, negative: true, target }),
                '>' => Box::new(Node::Atomic),
                '~' => Box::new(Node::Absent),
                '\'' => self.named_group('\'')?,
                '<' if self.ended() => return err(UNMATCHED),
                '<' if self.eat('=') => Box::new(|target| Node::Look { behind: true, negative: false, target }),
                '<' if self.eat('!') => Box::new(|target| Node::Look { behind: true, negative: true, target }),
                '<' => self.named_group('>')?,
                '(' if !self.ended() => {
                    let c = self.next();
                    let (number, by_name) = if c.is_some_and(|c| digit(c, 10).is_some()) {
                        self.i -= 1;
                        (self.name(')', true)?.1 as usize, false)
                    } else if is(c, '<') || is(c, '\'') {
                        let Tok::Backref { refs, .. } = self.named_backref(c)? else { return err(UNDEFINED) };
                        if !self.eat(')') {
                            return err(UNDEFINED);
                        }
                        (refs[0], true)
                    } else {
                        return err("invalid conditional pattern");
                    };
                    Box::new(move |target| Node::Condition { number, by_name, target })
                }
                c @ ('-' | 'i' | 'm' | 'x' | 'a' | 'd' | 'u') => return self.options(c),
                _ => return err(UNDEFINED),
            }
        } else {
            self.groups.push(None);
            let number = self.group_count();
            Box::new(move |target| Node::Memory { number, named: false, target })
        };
        self.fetch()?;
        let mut target = self.alternation(&Tok::Close)?;
        let mut node = make(target);
        if let Node::Condition { target: t, .. } = &mut node
            && !matches!(self.nodes[target], Node::Alt(_))
        {
            let empty = self.node(Node::Empty);
            target = self.node(Node::Alt(vec![target, empty]));
            *t = target;
        }
        let group = if let Node::Memory { number, .. } = node { Some(number) } else { None };
        let id = self.node(node);
        if let Some(number) = group {
            self.groups[number] = Some(id);
        }
        Ok(Enclosed::Node(id))
    }

    fn named_group(&mut self, close: char) -> R<Box<dyn Fn(usize) -> Node>> {
        let from = self.i;
        let (end, _) = self.name(close, false)?;
        self.groups.push(None);
        let number = self.group_count();
        let name = self.p[from..end].to_vec();
        match self.names.iter_mut().find(|(n, _)| *n == name) {
            Some((_, numbers)) => numbers.push(number),
            None => self.names.push((name, vec![number])),
        }
        self.named += 1;
        Ok(Box::new(move |target| Node::Memory { number, named: true, target }))
    }

    /// `(?imx-imx)` or `(?imx-imx:..)` from its first letter `c`.
    fn options(&mut self, mut c: char) -> R<Enclosed> {
        let mut opt = self.opt;
        let mut on = true;
        loop {
            match c {
                '-' => on = false,
                'x' => opt.extended = on,
                'i' => opt.icase = on,
                'm' => {}
                'a' | 'u' | 'd' if on => {
                    opt.ascii = c != 'u';
                    opt.posix_all = c == 'd';
                }
                ')' => return Ok(Enclosed::Options(opt)),
                ':' => {
                    let before = std::mem::replace(&mut self.opt, opt);
                    self.fetch()?;
                    let target = self.alternation(&Tok::Close)?;
                    self.opt = before;
                    return Ok(Enclosed::Node(self.node(Node::Options(target))));
                }
                _ => return err("undefined group option"),
            }
            let Some(next) = self.next() else { return err("end pattern in group") };
            c = char::from_u32(next).unwrap_or('\u{fffd}');
        }
    }

    /// fetch_char_property_to_ctype after `\p{` or `\p{^`: which characters with a multi-character
    /// folding it holds.
    fn property(&mut self) -> R<u128> {
        let from = self.i;
        let mut last = from;
        while let Some(c) = self.next() {
            last = self.i - 1;
            match char::from_u32(c) {
                Some('}') => {
                    if let Some(folds) = self.known_property(&self.p[from..last]) {
                        return Ok(folds);
                    }
                    break;
                }
                Some('(' | ')' | '{' | '|') => break,
                _ => {}
            }
        }
        self.named_error("invalid character property name {", (from, last), "}")
    }

    fn known_property(&self, name: &[u32]) -> Option<u128> {
        let ascii = name.iter().map(|c| char::from_u32(*c).filter(char::is_ascii));
        let name = ascii.collect::<Option<String>>()?.to_ascii_lowercase();
        match self.enc {
            None | Some(Enc::Utf8) => PROPERTIES.1.get(name.replace([' ', '-', '_'], "").as_str()).copied(),
            Some(Enc::Binary) => POSIX.contains(&name.as_str()).then_some(0),
            _ => (POSIX.contains(&name.as_str())
                || matches!(name.as_str(), "hiragana" | "katakana" | "han" | "latin" | "greek" | "cyrillic"))
            .then_some(0),
        }
    }

    /// fetch_token_in_cc
    fn class_token(&mut self) -> R<ClassTok> {
        let Some(code) = self.next() else { return Ok(ClassTok::End) };
        Ok(match char::from_u32(code).unwrap_or('\u{fffd}') {
            ']' => ClassTok::Close,
            '-' => ClassTok::Range,
            '\\' => return self.class_escape(),
            '[' if is(self.peek(), ':') && self.posix_end() => {
                self.i += 1;
                ClassTok::Posix
            }
            '[' => ClassTok::Open,
            '&' if self.eat('&') => ClassTok::And,
            _ => ClassTok::Char { code, escaped: false },
        })
    }

    fn class_escape(&mut self) -> R<ClassTok> {
        let Some(code) = self.next() else { return err("end pattern at escape") };
        let c = char::from_u32(code).unwrap_or('\u{fffd}');
        let code = match c {
            'w' | 'd' | 's' | 'h' => {
                return Ok(ClassTok::Type(if c == 'w' && !self.opt.ascii { property("word") } else { 0 }));
            }
            'W' | 'D' | 'S' | 'H' => {
                return Ok(ClassTok::Type(if c == 'W' && !self.opt.ascii { !property("word") } else { !0 }));
            }
            'p' | 'P' if self.eat('{') => {
                let negated = (c == 'P') != self.eat('^');
                return Ok(ClassTok::Property { negated });
            }
            'x' => self.hex(),
            '0'..='7' => {
                self.i -= 1;
                self.octal(3)
            }
            'n' => 0x0a,
            't' => 0x09,
            'r' => 0x0d,
            'f' => 0x0c,
            'v' => 0x0b,
            'a' => 0x07,
            'b' => 0x08,
            'e' => 0x1b,
            _ => code,
        };
        Ok(ClassTok::Char { code, escaped: true })
    }

    /// Whether the `:` at `i` starts a `:..:]` before any other unescaped `]` (else its `[` opens a set).
    fn posix_end(&mut self) -> bool {
        let mut j = self.i + 1;
        // An earlier look got as far: many `[:` stay linear.
        if j <= self.posix_seen.0 {
            return self.posix_seen.1;
        }
        let at = |j: usize| self.p.get(j).and_then(|c| char::from_u32(*c));
        let found = loop {
            match at(j) {
                Some(':') if at(j + 1) == Some(']') => break true,
                Some(']') => break false,
                Some('\\') => j += 2,
                _ if j >= self.p.len() => break false,
                _ => j += 1,
            }
        };
        self.posix_seen = (j, found);
        found
    }

    /// parse_posix_bracket after `[:`: which characters with a multi-character folding it holds, or
    /// None when it is none.
    fn posix(&mut self) -> R<Option<u128>> {
        const INVALID: &str = "invalid POSIX bracket type";
        let negated = self.eat('^');
        let rest: String = self.p[self.i..].iter().take(8).map(|c| char::from_u32(*c).unwrap_or('\u{fffd}')).collect();
        if rest.chars().count() >= 7
            && let Some(name) = POSIX.iter().find(|name| rest.starts_with(*name))
        {
            if !rest[name.len()..].starts_with(":]") {
                return err(INVALID);
            }
            self.i += name.len() + 2;
            let ascii = self.opt.ascii && !self.opt.posix_all;
            let folds = if ascii { 0 } else { property(name) };
            return Ok(Some(if negated { !folds } else { folds }));
        }
        let mut n = 0;
        while n <= 20 && self.peek().is_some_and(|c| !is(Some(c), ':') && !is(Some(c), ']')) {
            self.i += 1;
            n += 1;
        }
        if n <= 20 && self.eat(':') && self.eat(']') {
            return err(INVALID);
        }
        Ok(None)
    }

    /// parse_char_class after its `[`, through its `]`: what it holds, and whether it is negated.
    fn class(&mut self) -> R<(Set, bool)> {
        #[derive(PartialEq, Clone, Copy)]
        enum State {
            Start,
            /// After a character that may start a range, or a type or set that may not.
            Value(Option<u32>),
            Range(u32),
            Complete,
        }
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(Stop::Unknown);
        }
        let mut tok = self.class_token()?;
        let negated = matches!(tok, ClassTok::Char { code, escaped: false } if is(Some(code), '^'));
        if negated {
            tok = self.class_token()?;
        }
        if matches!(tok, ClassTok::Close) {
            if !self.p[self.i..].contains(&(']' as u32)) {
                return err("empty char-class");
            }
            tok = ClassTok::Char { code: ']' as u32, escaped: false };
        }
        let mut set = Set::default();
        let mut before: Option<Set> = None;
        let mut state = State::Start;
        loop {
            let mut next = None;
            // A character, or None for a type, whose characters `set` has.
            let value = match tok {
                ClassTok::Close => break,
                ClassTok::End => return err("premature end of char-class"),
                ClassTok::Char { code, .. } => Some(code),
                ClassTok::Posix => {
                    let start = self.i;
                    match self.posix()? {
                        Some(folds) => {
                            set.add(folds, Count::Many);
                            None
                        }
                        None => {
                            // Back to after the `[`.
                            self.i = start - 1;
                            Some('[' as u32)
                        }
                    }
                }
                ClassTok::Type(folds) => {
                    set.add(folds, Count::Many);
                    None
                }
                ClassTok::Property { negated } => {
                    let folds = self.property()?;
                    set.add(if negated { !folds } else { folds }, Count::Many);
                    None
                }
                ClassTok::Range => {
                    if let State::Range(_) = state {
                        Some('-' as u32)
                    } else {
                        let after = self.class_token()?;
                        let literal = matches!(after, ClassTok::Close | ClassTok::And);
                        next = Some(after);
                        if let State::Value(from) = state
                            && !literal
                        {
                            let Some(from) = from else { return err("unmatched range specifier in char-class") };
                            state = State::Range(from);
                            tok = next.unwrap();
                            continue;
                        }
                        Some('-' as u32)
                    }
                }
                ClassTok::Open => {
                    let (inner, negated) = self.class()?;
                    if negated {
                        set.add(!inner.folds, Count::Many);
                    } else {
                        set.add(inner.folds, inner.count);
                    }
                    tok = self.class_token()?;
                    continue;
                }
                ClassTok::And => {
                    if let State::Value(Some(from)) = state {
                        set.range(from, from);
                    }
                    state = State::Start;
                    let part = std::mem::take(&mut set);
                    match &mut before {
                        Some(all) => all.and(part),
                        None => before = Some(part),
                    }
                    tok = self.class_token()?;
                    continue;
                }
            };
            state = match (state, value) {
                (State::Range(_), None) => return err("char-class value at end of range"),
                (State::Range(from), Some(to)) => {
                    if from > to {
                        return err("empty range in char class");
                    }
                    set.range(from, to);
                    State::Complete
                }
                (state, value) => {
                    if let State::Value(Some(from)) = state {
                        set.range(from, from);
                    }
                    State::Value(value)
                }
            };
            tok = match next {
                Some(tok) => tok,
                None => self.class_token()?,
            };
        }
        if let State::Value(Some(from)) = state {
            set.range(from, from);
        }
        if let Some(mut all) = before {
            all.and(set);
            set = all;
        }
        self.depth -= 1;
        Ok((set, negated))
    }

    fn children(&self, id: usize) -> Vec<usize> {
        match &self.nodes[id] {
            Node::List(ids) | Node::Alt(ids) => ids.clone(),
            Node::Repeat { target, .. }
            | Node::Memory { target, .. }
            | Node::Options(target)
            | Node::Atomic(target)
            | Node::Absent(target)
            | Node::Condition { target, .. }
            | Node::Look { target, .. } => vec![*target],
            Node::Empty | Node::Char | Node::Anchor { .. } | Node::Call { .. } | Node::Backref { .. } => vec![],
        }
    }

    /// numbered_ref_check
    fn numbered_references(&self, id: usize) -> R<()> {
        if let Node::Backref { by_name: false, .. } = self.nodes[id] {
            return err("numbered backref/call is not allowed. (use name)");
        }
        self.children(id).into_iter().try_for_each(|c| self.numbered_references(c))
    }

    /// disable_noname_group_capture
    fn drop_unnamed_groups(&mut self, root: usize) -> R<()> {
        let mut map = vec![0; self.groups.len()];
        let mut count = 0;
        self.unnamed(root, &mut map, &mut count);
        self.renumber(root, &map)?;
        let kept: Vec<_> = (1..map.len()).filter(|i| map[*i] > 0).map(|i| self.groups[i]).collect();
        self.groups.truncate(1);
        self.groups.extend(kept);
        for (_, numbers) in &mut self.names {
            numbers.iter_mut().for_each(|n| *n = map[*n]);
        }
        Ok(())
    }

    fn unnamed(&mut self, id: usize, map: &mut [usize], count: &mut usize) {
        while let Node::Memory { number: 1.., named: false, target } = self.nodes[id] {
            self.nodes[id] = self.nodes[target].clone();
        }
        if let Node::Memory { number, named: true, .. } = &mut self.nodes[id] {
            *count += 1;
            map[*number] = *count;
            *number = *count;
            self.groups[map.iter().rposition(|n| n == count).unwrap()] = Some(id);
        }
        for c in self.children(id) {
            self.unnamed(c, map, count);
        }
    }

    fn renumber(&mut self, id: usize, map: &[usize]) -> R<()> {
        match &mut self.nodes[id] {
            Node::Backref { by_name: false, .. } => return err("numbered backref/call is not allowed. (use name)"),
            Node::Backref { refs, .. } => refs.iter_mut().for_each(|n| *n = map[*n]),
            Node::Condition { number, .. } => match map.get(*number) {
                Some(n) => *number = *n,
                None => return err("invalid backref number/name"),
            },
            _ => {}
        }
        self.children(id).into_iter().try_for_each(|c| self.renumber(c, map))
    }

    /// setup_subexp_call
    fn resolve_calls(&mut self, id: usize) -> R<()> {
        let Node::Call { name: (from, to), number, .. } = self.nodes[id] else {
            return self.children(id).into_iter().try_for_each(|c| self.resolve_calls(c));
        };
        let mut group = number;
        if number != 0 {
            if self.named > 0 {
                return err("numbered backref/call is not allowed. (use name)");
            }
            if number > self.group_count() {
                return self.named_error("undefined group <", (from, to), "> reference");
            }
        } else if from != to {
            group = match self.names.iter().find(|(n, _)| *n == self.p[from..to]) {
                None => return self.named_error("undefined name <", (from, to), "> reference"),
                Some((_, numbers)) if numbers.len() > 1 => {
                    return self.named_error("multiplex definition name <", (from, to), "> call");
                }
                Some((_, numbers)) => numbers[0],
            };
        }
        let Some(group) = self.groups[group] else {
            return self.named_error("undefined name <", (from, to), "> reference");
        };
        self.called.push(group);
        self.nodes[id] = Node::Call { name: (from, to), number, target: group };
        Ok(())
    }

    /// subexp_recursive_check_trav: which called groups call themselves.
    fn find_recursion(&mut self, id: usize) {
        if self.called.contains(&id) && !self.recursive.contains(&id) {
            self.mark1.push(id);
            if self.children(id).into_iter().fold(false, |r, c| self.calls_marked(c) | r) {
                self.recursive.push(id);
            }
            self.mark1.pop();
        }
        for c in self.children(id) {
            self.find_recursion(c);
        }
    }

    /// subexp_recursive_check
    fn calls_marked(&mut self, id: usize) -> bool {
        self.walk(false, |c| c.calls_marked_step(id))
    }

    fn calls_marked_step(&mut self, id: usize) -> bool {
        match self.nodes[id] {
            Node::Call { target, .. } => {
                let recursive = self.calls_marked(target);
                if recursive {
                    self.recursive_calls.push(id);
                }
                recursive
            }
            Node::Memory { .. } if self.mark2.contains(&id) => false,
            Node::Memory { .. } if self.mark1.contains(&id) => true,
            _ => {
                self.mark2.push(id);
                let recursive = self.children(id).into_iter().fold(false, |r, c| self.calls_marked(c) | r);
                self.mark2.pop();
                recursive
            }
        }
    }

    /// subexp_inf_recursive_check_trav
    fn never_ending(&mut self, id: usize) -> R<()> {
        if let Node::Memory { target, .. } = self.nodes[id]
            && self.recursive.contains(&id)
        {
            self.mark1.push(id);
            if self.recursion(target, true)? != Recursion::None {
                return err("never ending recursion");
            }
            self.mark1.pop();
        }
        self.children(id).into_iter().try_for_each(|c| self.never_ending(c))
    }

    /// subexp_inf_recursive_check. `head`: nothing was matched before `id`.
    fn recursion(&mut self, id: usize, head: bool) -> R<Recursion> {
        self.walk(Err(Stop::Unknown), |c| c.recursion_step(id, head))
    }

    fn recursion_step(&mut self, id: usize, mut head: bool) -> R<Recursion> {
        Ok(match self.nodes[id].clone() {
            Node::List(ids) => {
                let mut found = Recursion::None;
                for c in ids {
                    match self.recursion(c, head)? {
                        Recursion::Infinite => return Ok(Recursion::Infinite),
                        Recursion::Exists => found = Recursion::Exists,
                        Recursion::None => {}
                    }
                    head = head && !self.matches_something(c)?;
                }
                found
            }
            Node::Alt(ids) => {
                let mut all = Recursion::Exists;
                for c in ids {
                    match self.recursion(c, head)? {
                        Recursion::Infinite => return Ok(Recursion::Infinite),
                        Recursion::None => all = Recursion::None,
                        Recursion::Exists => {}
                    }
                }
                all
            }
            Node::Repeat { lower, target, .. } => match self.recursion(target, head)? {
                Recursion::Exists if lower == 0 => Recursion::None,
                r => r,
            },
            Node::Look { target, .. } | Node::Call { target, .. } => self.recursion(target, head)?,
            Node::Memory { target, .. }
            | Node::Options(target)
            | Node::Atomic(target)
            | Node::Absent(target)
            | Node::Condition { target, .. } => {
                if self.mark2.contains(&id) {
                    Recursion::None
                } else if self.mark1.contains(&id) {
                    if head { Recursion::Infinite } else { Recursion::Exists }
                } else {
                    self.mark2.push(id);
                    let r = self.recursion(target, head);
                    self.mark2.pop();
                    r?
                }
            }
            Node::Empty | Node::Char | Node::Anchor { .. } | Node::Backref { .. } => Recursion::None,
        })
    }

    /// get_min_match_length: whether it is more than 0.
    fn matches_something(&mut self, id: usize) -> R<bool> {
        self.walk(Err(Stop::Unknown), |c| c.matches_something_step(id))
    }

    fn matches_something_step(&mut self, id: usize) -> R<bool> {
        Ok(match self.nodes[id].clone() {
            Node::Char => true,
            Node::Empty | Node::Anchor { .. } | Node::Look { .. } | Node::Absent(_) => false,
            Node::Backref { open: true, .. } => false,
            Node::Backref { refs, .. } => {
                let mut all = true;
                for r in refs {
                    let Some(group) = self.groups.get(r).copied().flatten() else {
                        return err("invalid backref number/name");
                    };
                    all &= self.matches_something(group)?;
                }
                all
            }
            Node::Call { target, .. } if self.recursive_calls.contains(&id) => {
                self.minimums.get(&target).copied().unwrap_or(false)
            }
            Node::Call { target, .. } => self.matches_something(target)?,
            Node::List(ids) => {
                let mut any = false;
                for c in ids {
                    any |= self.matches_something(c)?;
                }
                any
            }
            Node::Alt(ids) => {
                let mut all = true;
                for c in ids {
                    all &= self.matches_something(c)?;
                }
                all
            }
            Node::Repeat { lower, target, .. } => lower > 0 && self.matches_something(target)?,
            Node::Memory { target, .. } => {
                if let Some(known) = self.minimums.get(&id) {
                    *known
                } else if self.mark1.contains(&id) {
                    false
                } else {
                    self.mark1.push(id);
                    let r = self.matches_something(target);
                    self.mark1.pop();
                    let r = r?;
                    self.minimums.insert(id, r);
                    r
                }
            }
            Node::Options(target) | Node::Atomic(target) | Node::Condition { target, .. } => {
                self.matches_something(target)?
            }
        })
    }

    /// setup_tree
    fn setup(&mut self, id: usize) -> R<()> {
        match self.nodes[id].clone() {
            Node::Backref { refs, .. } if refs.iter().any(|r| *r > self.group_count()) => {
                err("invalid backref number/name")
            }
            Node::Repeat { upper, target, .. } => {
                if upper != Some(0) {
                    self.matches_something(target)?;
                }
                self.setup(target)
            }
            Node::Condition { number, by_name, target } => {
                if !by_name && self.named > 0 {
                    return err("numbered backref/call is not allowed. (use name)");
                }
                if number > self.group_count() {
                    return err("invalid backref number/name");
                }
                self.setup(target)
            }
            Node::Look { behind: true, negative, target } => {
                const INVALID: &str = "invalid pattern in look-behind";
                if !self.allowed_in_lookbehind(target, negative) {
                    return err(INVALID);
                }
                self.setup(target)?;
                match self.length(target, 1) {
                    Length::Variable => err(INVALID),
                    Length::Fixed(_) | Length::TopAlternatives => Ok(()),
                }
            }
            _ => self.children(id).into_iter().try_for_each(|c| self.setup(c)),
        }
    }

    /// check_type_tree
    fn allowed_in_lookbehind(&self, id: usize, negative: bool) -> bool {
        match self.nodes[id] {
            Node::Backref { .. }
            | Node::Atomic(_)
            | Node::Absent(_)
            | Node::Condition { .. }
            | Node::Look { behind: false, .. }
            | Node::Anchor { in_lookbehind: false } => false,
            Node::Memory { .. } if negative => false,
            _ => self.children(id).into_iter().all(|c| self.allowed_in_lookbehind(c, negative)),
        }
    }

    /// get_char_length_tree1
    fn length(&mut self, id: usize, level: usize) -> Length {
        self.walk(Length::Variable, |c| c.length_step(id, level))
    }

    fn length_step(&mut self, id: usize, level: usize) -> Length {
        match self.nodes[id].clone() {
            Node::Char => Length::Fixed(1),
            Node::Empty | Node::Anchor { .. } | Node::Look { .. } | Node::Absent(_) => Length::Fixed(0),
            Node::Backref { .. } => Length::Variable,
            Node::List(ids) => {
                let mut sum = 0u64;
                for c in ids {
                    match self.length(c, level + 1) {
                        Length::Fixed(n) => sum = sum.saturating_add(n),
                        other => return other,
                    }
                }
                Length::Fixed(sum)
            }
            Node::Alt(ids) => {
                let mut lengths = Vec::new();
                for c in ids {
                    match self.length(c, level + 1) {
                        Length::Fixed(n) => lengths.push(n),
                        other => return other,
                    }
                }
                if lengths.iter().all(|n| *n == lengths[0]) {
                    Length::Fixed(lengths[0])
                } else if level == 1 {
                    Length::TopAlternatives
                } else {
                    Length::Variable
                }
            }
            Node::Repeat { lower, upper, target } if upper == Some(lower) => match self.length(target, level + 1) {
                Length::Fixed(n) => Length::Fixed(n.saturating_mul(lower.into())),
                other => other,
            },
            Node::Repeat { .. } => Length::Variable,
            Node::Call { .. } if self.recursive_calls.contains(&id) => Length::Variable,
            Node::Memory { target, .. } => {
                if let Some(n) = self.lengths.get(&id) {
                    return Length::Fixed(*n);
                }
                let length = self.length(target, level + 1);
                if let Length::Fixed(n) = length {
                    self.lengths.insert(id, n);
                }
                length
            }
            Node::Call { target, .. }
            | Node::Options(target)
            | Node::Atomic(target)
            | Node::Condition { target, .. } => self.length(target, level + 1),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Enc, Unmodelled, check, check_literal};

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
            assert_eq!(check(src, false), Ok(want.map(String::from)), "{src}");
        }
        // Too deep to recurse into.
        for open in ["(", "["] {
            assert_eq!(check(&open.repeat(100_000), false), Err(Unmodelled), "{open}");
        }
    }

    // From Ruby 4.0.6 `Regexp.new` with LC_ALL=C.UTF-8.
    #[test]
    fn describes_like_ruby() {
        for (source, binary, want) in [
            ("é #", false, "é #"),
            ("é/", false, r"\u00E9\/"),
            ("é\t", false, "\\u00E9\t"),
            (r"\/é", false, r"\/\u00E9"),
            ("é", true, r"\xC3\xA9"),
            (r"a\/", true, r"a\/"),
        ] {
            let enc = if binary { Enc::Binary } else { Enc::Utf8 };
            let pattern = super::encode(source.as_bytes(), binary, enc).unwrap();
            assert_eq!(super::describe(&pattern, enc), want, "{source} {binary}");
        }
    }

    /// `flags`, source and message (empty: it compiles) of random patterns, recorded with
    /// `Regexp.new` in Ruby 4.0.6; `␤` is a newline.
    #[test]
    fn recorded_patterns() {
        for case in include_str!("onigmo_cases.txt").lines() {
            let case = case.replace('␤', "\n");
            let [flags, source, want] = case.split('\t').collect::<Vec<_>>()[..] else { panic!("{case}") };
            let message = check_literal(source.as_bytes(), flags, false).unwrap();
            assert_eq!(message.as_deref().unwrap_or(""), want, "/{source}/{flags}");
        }
    }

    /// Linted code is not trusted: no pattern may overflow the stack or take exponential time.
    #[test]
    fn hostile_patterns_stop() {
        let calls = |n: usize, body: fn(usize) -> String| (1..=n).map(body).collect::<String>() + "(a)";
        let run = move || {
            for source in [
                calls(50, |i| format!(r"(\g<{0}>\g<{0}>)", i + 1)),
                calls(900, |i| format!(r"((((\g<{}>))))", 4 * i + 1)),
                format!("a{}", "{2}".repeat(100_000)),
                format!("a{}", "*+".repeat(100_000)),
                "(".repeat(100_000),
                "[".repeat(100_000),
                format!("(?<=(a{}))", r"\g<1>".repeat(5000)),
            ] {
                assert_eq!(check(&source, false), Err(Unmodelled), "{:.40}", source);
            }
            super::lexed_source(&r"\M-".repeat(100_000), "/", 3.1);
        };
        std::thread::Builder::new().stack_size(crate::runner::STACK_SIZE).spawn(run).unwrap().join().unwrap();
    }

    #[test]
    fn sources_as_lexed() {
        for (content, opening, target, want) in [
            ("a\\\nb\\\\\nc", "/", 2.7, &b"ab\\\\\nc"[..]),
            (r"a\/\-\é\.", "/", 3.2, r"a/\-\é\.".as_bytes()),
            (r"\!\/", "%r!", 3.2, br"!\/"),
            (r"\}\{", "%r{", 3.2, br"\}\{"),
            (r"\M-a\cA", "/", 3.0, br"\M-a\cA"),
            (r"\M-ax\cA\C-\M-a\c?", "/", 3.1, b"\xE1x\x01\x81\x7f"),
            (r"\M-é\cé\M-\é\M-\C-\x41", "/", 3.1, b"\xE9\x89\xE9\x81"),
            (r"\M-\M-a\c\c\ca\M-あ", "/", 3.1, b"\xCD-a\x03\x01\\M-\xE3\x81\x82"),
        ] {
            assert_eq!(super::lexed_source(content, opening, target), want, "{content}");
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
            ("(?#a", Some("end pattern in group")),
        ];
        for (src, want) in cases {
            assert_eq!(check(src, true), Ok(want.map(String::from)), "{src}");
        }
    }

    #[test]
    fn binary_sources() {
        let message = |source| check_literal(source, "", true).unwrap();
        assert_eq!(message(br"\p{L}").as_deref(), Some(r"invalid character property name {L}: /\p{L}/"));
        assert_eq!(message(br"\p{Upper}\p{Word}\p{ASCII}"), None);
        assert_eq!(message(b"\xff("), Some(r"end pattern with unmatched parenthesis: /\xFF(/".into()));
        assert_eq!(
            check_literal(b"\xE1", "", false).unwrap().as_deref(),
            Some(r"invalid multibyte character: /\xE1/")
        );
    }
}
