//! The parts of the rbs gem (4.2.0) Spoom's RBS comments to sigs translation uses: the lexer
//! (`src/lexer.re`) and the parser (`src/parser.c`) of method types, types and type aliases. Types
//! come out as RBI's `RBS::TypeTranslator` (rbi 0.5.0) translates them.

use super::sorbet_rbi_type::{Key, Type};

/// The token types the parser tells apart (`T::Other`: any other, always an error).
#[derive(Clone, Copy, Debug, PartialEq)]
enum T {
    LParen,
    RParen,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    Comma,
    Bar,
    Hat,
    Amp,
    Question,
    Star,
    Star2,
    Arrow,
    FatArrow,
    Eq,
    Colon,
    Colon2,
    Lt,
    Gt,
    Aref,
    Integer,
    Symbol,
    QuotedSymbol,
    Str,
    LIdent,
    UIdent,
    ULIdent,
    ULLIdent,
    NonAsciiIdent,
    BangIdent,
    QIdent,
    Keyword,
    Comment,
    Trivia,
    Other,
    Eof,
}

const KEYWORDS: &[&str] = &[
    "alias",
    "attr_accessor",
    "attr_reader",
    "attr_writer",
    "bool",
    "bot",
    "class",
    "def",
    "end",
    "extend",
    "false",
    "in",
    "include",
    "instance",
    "interface",
    "module",
    "nil",
    "out",
    "prepend",
    "private",
    "public",
    "self",
    "singleton",
    "top",
    "true",
    "type",
    "unchecked",
    "untyped",
    "void",
    "use",
    "as",
    "__todo__",
    "skip",
    "return",
];

fn ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || (!c.is_ascii() && c != '\u{fffd}')
}

/// The end of `ident_start ident_char*` at `i`.
fn ident(s: &str, i: usize) -> Option<usize> {
    let rest = &s[i..];
    let first = rest.chars().next().filter(|c| ident_char(*c) && !c.is_ascii_digit())?;
    let tail = &rest[first.len_utf8()..];
    Some(i + first.len_utf8() + tail.find(|c| !ident_char(c)).unwrap_or(tail.len()))
}

/// The end of a `dqstring` at `i` (its opening quote).
fn double_quoted(s: &str, i: usize) -> Option<usize> {
    let b = s.as_bytes();
    let mut j = i + 1;
    loop {
        match *b.get(j)? {
            b'"' => return Some(j + 1),
            0 => return None,
            b'\\' => match *b.get(j + 1)? {
                b'u' if b.get(j + 2..j + 6).is_some_and(|h| h.iter().all(u8::is_ascii_hexdigit)) => j += 6,
                b'x' if matches!(b.get(j + 2), Some(b'0'..=b'9' | b'a'..=b'f')) => j += 3,
                b'u' | b'x' => return None,
                _ => j += 2,
            },
            _ => j += 1,
        }
    }
}

/// The end of an `sqstring` at `i`: the longest match, so a quote after a backslash closes the string
/// only when no other quote follows.
fn single_quoted(s: &str, i: usize) -> Option<usize> {
    let b = s.as_bytes();
    let mut end = None;
    for j in i + 1..b.len() {
        match b[j] {
            0 => break,
            b'\'' => {
                end = Some(j + 1);
                if b[j - 1] != b'\\' {
                    break;
                }
            }
            _ => {}
        }
    }
    end
}

/// The end of a `global_ident` at `i`.
fn global_ident(s: &str, i: usize) -> Option<usize> {
    let rest = &s[i..];
    let b = rest.as_bytes();
    let run = |f: &dyn Fn(char) -> bool| rest.find(|c| !f(c)).unwrap_or(rest.len());
    let digits = run(&|c| c.is_ascii_digit());
    let word = run(&|c| !" \t\r\n:;=.,!\"$%&()*+~|\\'[]{}/<>^\0".contains(c));
    let special = match b.first() {
        Some(b'-') if b.get(1).is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_') => 2,
        Some(c) if b"~*$?!@\\/;,.=:<>\"&'`+".contains(c) => 1,
        _ => 0,
    };
    let n = digits.max(word).max(special);
    (n > 0).then_some(i + n)
}

/// `rbs_lexer_next_token`: the type and the end of the token at `i`.
fn next_token(s: &str, i: usize) -> (T, usize) {
    let rest = &s[i..];
    let Some(c) = rest.chars().next() else { return (T::Eof, i) };
    // The first of the spellings (longest first) that is there.
    let pick = |spellings: &[(&str, T)]| {
        spellings.iter().find(|(p, _)| rest.starts_with(p)).map(|(p, t)| (*t, i + p.len()))
    };
    let number = |i: usize| {
        let n = s[i..].find(|c: char| !c.is_ascii_digit() && c != '_').unwrap_or(s.len() - i);
        (s[i..].starts_with(|c: char| c.is_ascii_digit())).then_some((T::Integer, i + n))
    };
    let fixed: &[(&str, T)] = match c {
        '\0' => return (T::Eof, i),
        ' ' | '\t' => return (T::Trivia, i + rest.find(|c| c != ' ' && c != '\t').unwrap_or(rest.len())),
        '\n' | '\r' => return (T::Trivia, i + 1),
        '(' => &[("(", T::LParen)],
        ')' => &[(")", T::RParen)],
        '[' => &[("[]=", T::Other), ("[]", T::Aref), ("[", T::LBracket)],
        ']' => &[("]", T::RBracket)],
        '{' => &[("{", T::LBrace)],
        '}' => &[("}", T::RBrace)],
        ',' => &[(",", T::Comma)],
        '|' => &[("|", T::Bar)],
        '^' => &[("^", T::Hat)],
        '&' => &[("&", T::Amp)],
        '?' => &[("?", T::Question)],
        '*' => &[("**", T::Star2), ("*", T::Star)],
        '=' => &[("===", T::Other), ("=>", T::FatArrow), ("==", T::Other), ("=~", T::Other), ("=", T::Eq)],
        '<' => &[("<=>", T::Other), ("<<", T::Other), ("<=", T::Other), ("<", T::Lt)],
        '>' => &[(">=", T::Other), (">>", T::Other), (">", T::Gt)],
        '!' => &[("!=", T::Other), ("!~", T::Other), ("!", T::Other)],
        '-' => {
            if rest.starts_with("--") {
                return (T::Other, i + rest.find('\0').unwrap_or(rest.len()));
            }
            if let Some(n) = number(i + 1) {
                return n;
            }
            &[("->", T::Arrow), ("-@", T::Other), ("-", T::Other)]
        }
        '+' => {
            if let Some(n) = number(i + 1) {
                return n;
            }
            &[("+@", T::Other), ("+", T::Other)]
        }
        '%' => {
            let close = match rest.as_bytes().get(2) {
                Some(b'{') => '}',
                Some(b'(') => ')',
                Some(b'[') => ']',
                Some(b'|') => '|',
                Some(b'<') => '>',
                _ => '\0',
            };
            let end = rest.starts_with("%a").then(|| rest.get(3..)?.find([close, '\0'])).flatten();
            return match end {
                Some(n) if close != '\0' && rest[3 + n..].starts_with(close) => (T::Other, i + 3 + n + 1),
                _ => (T::Other, i + 1),
            };
        }
        '`' => {
            let mut inner = rest[1..].char_indices();
            let closed = match inner.next() {
                Some((_, f)) if !matches!(f, ' ' | ':' | '\0') => {
                    inner.find(|(_, c)| matches!(c, '`' | '\0')).filter(|(_, c)| *c == '`')
                }
                _ => None,
            };
            return closed.map_or((T::Other, i + 1), |(n, _)| (T::QIdent, i + 1 + n + 1));
        }
        '"' => return double_quoted(s, i).map_or((T::Other, i + 1), |e| (T::Str, e)),
        '\'' => return single_quoted(s, i).map_or((T::Other, i + 1), |e| (T::Str, e)),
        ':' => {
            let quoted = match rest.as_bytes().get(1) {
                Some(b'"') => double_quoted(s, i + 1),
                Some(b'\'') => single_quoted(s, i + 1),
                _ => None,
            };
            if let Some(e) = quoted {
                return (T::QuotedSymbol, e);
            }
            if rest.starts_with(":$")
                && let Some(e) = global_ident(s, i + 2)
            {
                return (T::Symbol, e);
            }
            let ats = rest[1..].bytes().take(2).take_while(|b| *b == b'@').count();
            if let Some(e) = ident(s, i + 1 + ats) {
                return (T::Symbol, e + usize::from(s[e..].starts_with(['!', '?', '='])));
            }
            const OPERATORS: &[&str] = &[
                ":===", ":<=>", ":[]=", ":==", ":=~", ":!=", ":!~", ":<=", ":<<", ":>=", ":>>", ":-@", ":+@", ":**", ":[]",
                ":|", ":&", ":/", ":%", ":~", ":`", ":^", ":!", ":<", ":>", ":-", ":+", ":*",
            ];
            if let Some(o) = OPERATORS.iter().find(|o| rest.starts_with(**o)) {
                return (T::Symbol, i + o.len());
            }
            &[("::", T::Colon2), (":", T::Colon)]
        }
        '#' => {
            let end = i + rest.find(['\n', '\0', '\u{fffd}']).unwrap_or(rest.len());
            return (T::Comment, end - usize::from(s[..end].ends_with('\r') && s[end..].starts_with('\n')));
        }
        '0'..='9' => return number(i).unwrap(),
        '@' => {
            let ats = if rest.starts_with("@@") { 2 } else { 1 };
            return (T::Other, ident(s, i + ats).unwrap_or(i + 1));
        }
        '$' => return (T::Other, global_ident(s, i + 1).unwrap_or(i + 1)),
        _ => {
            let Some(end) = ident(s, i) else { return (T::Other, i + c.len_utf8()) };
            let word = &s[i..end];
            for compound in ["class-alias", "module-alias", "module-self"] {
                if rest.starts_with(compound) && end - i < compound.len() {
                    return (T::Other, i + compound.len());
                }
            }
            if s[end..].starts_with('!') {
                return (T::BangIdent, end + 1);
            }
            if s[end..].starts_with('=') {
                return (T::Other, end + 1);
            }
            let kind = if KEYWORDS.contains(&word) {
                T::Keyword
            } else {
                match (c, word.as_bytes().get(1)) {
                    ('a'..='z', _) => T::LIdent,
                    ('A'..='Z', _) => T::UIdent,
                    ('_', None | Some(b'a'..=b'z' | b'0'..=b'9' | b'_')) => T::ULLIdent,
                    ('_', Some(b'A'..=b'Z')) => T::ULIdent,
                    _ => T::NonAsciiIdent,
                }
            };
            return (kind, end);
        }
    };
    pick(fixed).unwrap()
}

/// The comments written inside an RBS source (`Spoom::RBS::Comment#inner_comments`).
pub fn inner_comments(s: &str) -> Vec<&str> {
    let (mut out, mut i) = (Vec::new(), 0);
    loop {
        let (t, end) = next_token(s, i);
        match t {
            T::Eof => return out,
            T::Comment => out.push(&s[i..end]),
            _ => {}
        }
        i = end;
    }
}

#[derive(Debug, PartialEq)]
pub enum Fail {
    /// `RBS::ParsingError`.
    Syntax,
    /// Nested too deeply to follow.
    Unsupported,
}

type R<X> = Result<X, Fail>;

const MAX_DEPTH: usize = 100;

/// An RBS function: positional (type, name) lists and keywords. `untyped`: `(?) -> T`.
#[derive(Default)]
pub struct Function {
    pub untyped: bool,
    pub required: Vec<Param>,
    pub optional: Vec<Param>,
    pub rest: Option<Param>,
    pub trailing: Vec<Param>,
    pub req_kw: Vec<(String, Type)>,
    pub opt_kw: Vec<(String, Type)>,
    pub rest_kw: Option<Param>,
    /// `**nil`
    pub no_kw: bool,
    pub returns: Type,
}

pub type Param = (Type, Option<String>);

/// A block of a function type.
pub struct Block {
    pub required: bool,
    pub proc: Type,
}

pub struct MethodType {
    pub type_params: Vec<String>,
    pub function: Function,
    pub block: Option<Block>,
}

/// Which base types a type may be (`void_allowed`, `self_allowed`, `classish_allowed`).
#[derive(Clone, Copy)]
struct Allow {
    void: bool,
    this: bool,
    classish: bool,
}

impl Allow {
    fn void(self, void: bool) -> Allow {
        Allow { void, ..self }
    }
}

const ANY: Allow = Allow { void: true, this: true, classish: true };
const PLAIN: Allow = Allow { void: false, this: false, classish: false };

struct Parser<'a> {
    s: &'a str,
    /// The tokens but trivia and comments: (type, start, end), the end of the source last.
    tokens: Vec<(T, usize, usize)>,
    /// Index of `next_token`.
    at: usize,
    vars: Vec<String>,
    depth: usize,
    /// See `Parsed`.
    odd_name: bool,
}

/// What a source gives, and whether it has a quoted name or symbol key that is no identifier. RBI
/// prints names as they are, which would make code of a comment's text
/// (``untyped `a: system("x")` ``): such a translation is never written.
pub type Parsed<X> = (X, bool);

impl<'a> Parser<'a> {
    /// A name RBI prints as it is: noted when it is no identifier.
    fn printed(&mut self, name: String) -> String {
        self.odd_name |= !plain(&name);
        name
    }

    fn new(s: &'a str) -> Parser<'a> {
        let (mut tokens, mut i) = (Vec::new(), 0);
        loop {
            let (t, end) = next_token(s, i);
            if !matches!(t, T::Trivia | T::Comment) {
                tokens.push((t, i, end));
            }
            if t == T::Eof {
                break;
            }
            i = end;
        }
        Parser { s, tokens, at: 0, vars: Vec::new(), depth: 0, odd_name: false }
    }

    fn token(&self, ahead: usize) -> (T, usize, usize) {
        self.tokens[(self.at + ahead).min(self.tokens.len() - 1)]
    }

    fn peek(&self, t: T) -> bool {
        self.token(0).0 == t
    }

    fn peek2(&self, a: T, b: T) -> bool {
        self.peek(a) && self.token(1).0 == b
    }

    /// The next token's text when it is a keyword.
    fn keyword(&self) -> Option<&'a str> {
        let (t, s, e) = self.token(0);
        (t == T::Keyword).then(|| &self.s[s..e])
    }

    fn advance(&mut self) -> (T, &'a str) {
        let (t, s, e) = self.token(0);
        self.at += 1;
        (t, &self.s[s..e])
    }

    fn eat(&mut self, t: T) -> bool {
        let there = self.peek(t);
        self.at += usize::from(there);
        there
    }

    fn expect(&mut self, t: T) -> R<()> {
        if self.eat(t) { Ok(()) } else { Err(Fail::Syntax) }
    }

    /// The tokens `ahead` and after it touch.
    fn touch(&self, ahead: usize) -> bool {
        self.token(ahead).2 == self.token(ahead + 1).1
    }

    /// `is_keyword_token` of the token `ahead`.
    fn name_token(t: T) -> bool {
        matches!(
            t,
            T::LIdent | T::UIdent | T::ULIdent | T::ULLIdent | T::NonAsciiIdent | T::QIdent | T::BangIdent | T::Keyword
        )
    }

    /// `is_keyword`: a keyword argument's or a record's `name:` or `name?:`.
    fn is_key(&self) -> bool {
        Self::name_token(self.token(0).0)
            && self.touch(0)
            && (self.token(1).0 == T::Colon
                || (self.token(1).0 == T::Question && self.token(2).0 == T::Colon && self.touch(1)))
    }

    /// `name:` or `name?:`: the name, as written.
    fn key(&mut self) -> String {
        let text = self.advance().1.to_string();
        // A name in backticks keeps them here.
        let mut name = self.printed(text);
        if self.eat(T::Question) {
            name.push('?');
        }
        self.at += 1;
        name
    }

    /// `parse_type_name`: the name and the token type of its last part.
    fn type_name(&mut self) -> R<(String, T)> {
        let mut name = String::new();
        if self.peek(T::Colon2) {
            if !self.touch(0) {
                return Err(Fail::Syntax);
            }
            self.at += 1;
            name.push_str("::");
        }
        while self.peek2(T::UIdent, T::Colon2) && self.touch(0) && self.touch(1) {
            name.push_str(self.advance().1);
            self.at += 1;
            name.push_str("::");
        }
        let alias_keyword = matches!(self.keyword(), Some("skip" | "return"));
        let (t, last) = self.advance();
        name.push_str(last);
        match t {
            T::Keyword if alias_keyword => Ok((name, T::LIdent)),
            T::LIdent | T::ULIdent | T::UIdent => Ok((name, t)),
            _ => Err(Fail::Syntax),
        }
    }

    /// `parse_type_list` up to (not over) the `]`.
    fn type_list(&mut self, allow: Allow) -> R<Vec<Type>> {
        let mut types = Vec::new();
        loop {
            types.push(self.union(allow)?);
            let comma = self.eat(T::Comma);
            if self.peek(T::RBracket) {
                return Ok(types);
            }
            if !comma {
                return Err(Fail::Syntax);
            }
        }
    }

    fn type_args(&mut self, allow: Allow) -> R<Vec<Type>> {
        if !self.eat(T::LBracket) {
            return Ok(Vec::new());
        }
        let args = self.type_list(allow)?;
        self.expect(T::RBracket)?;
        Ok(args)
    }

    /// `rbs_parse_type`
    fn union(&mut self, allow: Allow) -> R<Type> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(Fail::Unsupported);
        }
        let mut types = vec![self.intersection(allow)?];
        while self.peek(T::Bar) {
            if types[0] == Type::Void {
                return Err(Fail::Syntax);
            }
            self.at += 1;
            types.push(self.intersection(allow.void(false))?);
        }
        self.depth -= 1;
        Ok(if types.len() == 1 { types.remove(0) } else { Type::Any(types).simplify() })
    }

    fn intersection(&mut self, allow: Allow) -> R<Type> {
        let mut types = vec![self.optional(allow)?];
        while self.peek(T::Amp) {
            if types[0] == Type::Void {
                return Err(Fail::Syntax);
            }
            self.at += 1;
            types.push(self.optional(allow.void(false))?);
        }
        Ok(if types.len() == 1 { types.remove(0) } else { Type::All(types).simplify() })
    }

    fn optional(&mut self, allow: Allow) -> R<Type> {
        let t = self.simple(allow)?;
        if !self.peek(T::Question) {
            return Ok(t);
        }
        if t == Type::Void {
            return Err(Fail::Syntax);
        }
        self.at += 1;
        Ok(Type::Nilable(Box::new(t)).simplify())
    }

    fn simple(&mut self, allow: Allow) -> R<Type> {
        let class = |n: &str| Ok(Type::Simple(n.into()));
        match self.token(0).0 {
            T::LParen => {
                self.at += 1;
                let t = self.union(allow)?;
                self.expect(T::RParen)?;
                Ok(t)
            }
            T::Integer => {
                self.at += 1;
                class("Integer")
            }
            T::Str => {
                self.at += 1;
                class("String")
            }
            T::Symbol | T::QuotedSymbol => {
                self.at += 1;
                class("Symbol")
            }
            T::LBracket => {
                self.at += 1;
                let types = if self.peek(T::RBracket) { Vec::new() } else { self.type_list(allow.void(false))? };
                self.expect(T::RBracket)?;
                Ok(Type::Tuple(types))
            }
            T::Aref => {
                self.at += 1;
                Ok(Type::Tuple(Vec::new()))
            }
            T::LBrace => {
                self.at += 1;
                self.record(allow.void(false))
            }
            T::Hat => {
                self.at += 1;
                let (function, _, this) = self.function(true, allow.void(false))?;
                Ok(proc_of(function, this))
            }
            T::Keyword => self.keyword_type(allow),
            T::UIdent if self.vars.iter().any(|v| v == self.text(0)) => {
                Ok(Type::TypeParameter(self.advance().1.to_string()))
            }
            T::UIdent | T::ULIdent | T::LIdent | T::Colon2 => self.instance(),
            _ => Err(Fail::Syntax),
        }
    }

    fn text(&self, ahead: usize) -> &'a str {
        let (_, s, e) = self.token(ahead);
        &self.s[s..e]
    }

    fn keyword_type(&mut self, allow: Allow) -> R<Type> {
        let word = self.keyword().unwrap();
        if matches!(word, "skip" | "return") {
            return self.instance();
        }
        self.at += 1;
        Ok(match word {
            "bool" => Type::Boolean,
            "bot" => Type::NoReturn,
            "class" if allow.classish => Type::Simple("Class".into()),
            "instance" if allow.classish => Type::AttachedClass,
            "nil" => Type::Simple("NilClass".into()),
            "self" if allow.this => Type::SelfType,
            "top" => Type::Anything,
            "void" if allow.void => Type::Void,
            "untyped" | "__todo__" => Type::Untyped,
            "true" => Type::Simple("TrueClass".into()),
            "false" => Type::Simple("FalseClass".into()),
            "singleton" => {
                self.expect(T::LParen)?;
                let (name, T::UIdent) = self.type_name()? else { return Err(Fail::Syntax) };
                self.expect(T::RParen)?;
                let args = self.type_args(allow.void(true))?;
                Type::ClassOf(Box::new(Type::Simple(name)), args)
            }
            _ => return Err(Fail::Syntax),
        })
    }

    /// `parse_instance_type`: a class, an interface (untyped to RBI) or a type alias (camelized).
    fn instance(&mut self) -> R<Type> {
        let (name, kind) = self.type_name()?;
        let args = self.type_args(ANY)?;
        Ok(match kind {
            T::UIdent if args.is_empty() => Type::Simple(name),
            T::UIdent => {
                let generic = match name.strip_prefix("::").unwrap_or(&name) {
                    n @ ("Array" | "Class" | "Enumerable" | "Enumerator" | "Enumerator::Chain" | "Enumerator::Lazy"
                    | "Hash" | "Module" | "Set" | "Range") => format!("::T::{n}"),
                    _ => name,
                };
                Type::Generic(generic, args)
            }
            T::ULIdent => Type::Untyped,
            _ => Type::Simple(alias_name(&name)),
        })
    }

    fn record(&mut self, allow: Allow) -> R<Type> {
        let mut fields: Vec<(Key, Type)> = Vec::new();
        while !self.peek(T::RBrace) {
            let optional = self.eat(T::Question);
            let key = if self.is_key() {
                Key::Sym(self.key())
            } else {
                let (t, text) = self.advance();
                let key = match t {
                    T::Symbol => Key::Sym(self.printed(text[1..].to_string())),
                    T::QuotedSymbol => Key::Sym(self.printed(unquote(&text[1..]))),
                    T::Str => Key::Str(unquote(text)),
                    T::Integer => Key::Other(text.to_string()),
                    T::Keyword if matches!(text, "true" | "false") => Key::Other(text.to_string()),
                    _ => return Err(Fail::Syntax),
                };
                self.expect(T::FatArrow)?;
                key
            };
            if fields.iter().any(|(k, _)| *k == key) {
                return Err(Fail::Syntax);
            }
            let t = self.union(allow)?;
            fields.push((key, if optional { Type::Nilable(Box::new(t)).simplify() } else { t }));
            if !self.eat(T::Comma) {
                break;
            }
        }
        self.expect(T::RBrace)?;
        Ok(Type::Shape(fields))
    }

    /// `parse_function_param`
    fn param(&mut self, allow: Allow) -> R<Param> {
        let t = self.union(allow.void(false))?;
        if self.peek(T::Comma) || self.peek(T::RParen) {
            return Ok((t, None));
        }
        let (kind, text) = self.advance();
        if !Self::name_token(kind) {
            return Err(Fail::Syntax);
        }
        Ok((t, Some(if kind == T::QIdent { self.printed(unquote(text)) } else { text.to_string() })))
    }

    /// `parse_params` and the `)`.
    fn params(&mut self, allow: Allow) -> R<Function> {
        #[derive(PartialEq, PartialOrd)]
        enum Part {
            Required,
            Optional,
            Trailing,
            Keywords,
        }
        let mut f = Function::default();
        if self.peek2(T::Question, T::RParen) {
            self.at += 2;
            f.untyped = true;
            return Ok(f);
        }
        let mut part = Part::Required;
        loop {
            match self.token(0).0 {
                T::Question => {
                    // After an optional keyword that ends the positional ones the comma can be left out.
                    let first = part < Part::Trailing;
                    if part < Part::Optional {
                        part = Part::Optional;
                    } else if part == Part::Trailing {
                        part = Part::Keywords;
                    }
                    self.at += 1;
                    if self.is_key() {
                        self.keyword_param(&mut f, true, allow)?;
                        part = Part::Keywords;
                        if self.eat(T::Comma) || first {
                            continue;
                        }
                        break;
                    }
                    if part == Part::Keywords {
                        return Err(Fail::Syntax);
                    }
                    let p = self.param(allow)?;
                    f.optional.push(p);
                }
                T::Star if part < Part::Trailing => {
                    self.at += 1;
                    f.rest = Some(self.param(allow)?);
                    part = Part::Trailing;
                }
                T::Star2 => {
                    self.at += 1;
                    let nil = self.keyword() == Some("nil");
                    let p = self.param(allow)?;
                    f.no_kw = nil && p.0 == Type::Simple("NilClass".into());
                    f.rest_kw = Some(p);
                    part = Part::Keywords;
                }
                _ if self.is_key() => {
                    self.keyword_param(&mut f, false, allow)?;
                    part = Part::Keywords;
                }
                T::RParen => break,
                _ if part == Part::Keywords => break,
                _ => {
                    let p = self.param(allow)?;
                    if part == Part::Required {
                        f.required.push(p);
                    } else {
                        part = Part::Trailing;
                        f.trailing.push(p);
                    }
                }
            }
            if !self.eat(T::Comma) {
                break;
            }
        }
        self.expect(T::RParen)?;
        Ok(f)
    }

    fn keyword_param(&mut self, f: &mut Function, optional: bool, allow: Allow) -> R<()> {
        let name = self.key();
        if f.req_kw.iter().chain(&f.opt_kw).any(|(n, _)| *n == name) {
            return Err(Fail::Syntax);
        }
        let (t, _) = self.param(allow)?;
        if optional { &mut f.opt_kw } else { &mut f.req_kw }.push((name, t));
        Ok(())
    }

    /// `[self: T]`
    fn self_type(&mut self, allow: Allow) -> R<Option<Type>> {
        if !self.eat(T::LBracket) {
            return Ok(None);
        }
        if self.keyword() != Some("self") {
            return Err(Fail::Syntax);
        }
        self.at += 1;
        self.expect(T::Colon)?;
        let t = self.union(allow.void(false))?;
        self.expect(T::RBracket)?;
        Ok(Some(t))
    }

    /// `parse_function`: the function, its block and its self type (`proc`: a proc type, which can
    /// have one).
    fn function(&mut self, proc: bool, allow: Allow) -> R<(Function, Option<Block>, Option<Type>)> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(Fail::Unsupported);
        }
        let mut f = if self.eat(T::LParen) { self.params(allow)? } else { Function::default() };
        let this = if proc { self.self_type(allow)? } else { None };
        if !proc && f.untyped && !self.peek(T::Arrow) {
            return Err(Fail::Syntax);
        }
        let required = !self.peek2(T::Question, T::LBrace);
        self.at += usize::from(!required);
        let mut block = None;
        if self.eat(T::LBrace) {
            let mut b = if self.eat(T::LParen) { self.params(allow)? } else { Function::default() };
            let this = self.self_type(allow)?;
            self.expect(T::Arrow)?;
            b.returns = self.optional(allow.void(true))?;
            self.expect(T::RBrace)?;
            block = Some(Block { required, proc: proc_of(b, this) });
        }
        self.expect(T::Arrow)?;
        f.returns = self.optional(allow.void(true))?;
        self.depth -= 1;
        Ok((f, block, this))
    }

    /// `parse_type_params` (`module`: a type alias's).
    fn type_params(&mut self, module: bool) -> R<Vec<String>> {
        let mut names = Vec::new();
        if !self.eat(T::LBracket) {
            return Ok(names);
        }
        let mut defaults = false;
        loop {
            if module && self.keyword() == Some("unchecked") {
                self.at += 1;
            }
            if module && matches!(self.keyword(), Some("in" | "out")) {
                self.at += 1;
            }
            let name = self.text(0).to_string();
            self.expect(T::UIdent)?;
            self.vars.push(name.clone());
            names.push(name);
            let mut bounds = [false; 2];
            for _ in 0..2 {
                let bound = if self.peek(T::Lt) {
                    0
                } else if self.peek(T::Gt) {
                    1
                } else {
                    break;
                };
                if std::mem::replace(&mut bounds[bound], true) {
                    return Err(Fail::Syntax);
                }
                self.at += 1;
                self.union(PLAIN)?;
            }
            if module {
                if self.eat(T::Eq) {
                    self.union(PLAIN.void(true))?;
                    defaults = true;
                } else if defaults {
                    return Err(Fail::Syntax);
                }
            }
            if !self.eat(T::Comma) {
                self.expect(T::RBracket)?;
                return Ok(names);
            }
        }
    }
}

/// `RBS::Parser.parse_method_type`: what follows a complete method type is ignored.
pub fn parse_method_type(s: &str) -> R<Parsed<MethodType>> {
    let mut p = Parser::new(s);
    let type_params = p.type_params(false)?;
    let (function, block, _) = p.function(false, Allow { void: false, ..ANY })?;
    Ok((MethodType { type_params, function, block }, p.odd_name))
}

/// `RBS::Parser.parse_type`: what follows a complete type is ignored.
pub fn parse_type(s: &str) -> R<Parsed<Type>> {
    let mut p = Parser::new(s);
    let t = p.union(ANY)?;
    Ok((t, p.odd_name))
}

/// A `type name = T` declaration alone in its source: its Sorbet name and type.
pub fn parse_type_alias(s: &str) -> R<Parsed<(String, Type)>> {
    let mut p = Parser::new(s);
    if p.keyword() != Some("type") {
        return Err(Fail::Syntax);
    }
    p.at += 1;
    let (name, T::LIdent) = p.type_name()? else { return Err(Fail::Syntax) };
    p.type_params(true)?;
    p.expect(T::Eq)?;
    let t = p.union(PLAIN)?;
    p.expect(T::Eof)?;
    Ok(((alias_name(&name), t), p.odd_name))
}

/// `name.gsub(/(?:^|_)([a-z\d]*)/i)`, each match capitalized: a type alias's name as a constant.
fn alias_name(name: &str) -> String {
    let at = name.rfind("::").map_or(0, |i| i + 2);
    let mut out = name[..at].to_string();
    let mut upcase = true;
    for c in name[at..].chars() {
        if c == '_' {
            upcase = true;
        } else {
            out.push(if upcase { c.to_ascii_uppercase() } else { c });
            upcase = false;
        }
    }
    out
}

/// TypeTranslator#translate_function: a proc type.
fn proc_of(f: Function, this: Option<Type>) -> Type {
    let bind = this.map(Box::new);
    if f.untyped {
        return Type::Proc { params: vec![("arg0".into(), Type::Untyped)], returns: Box::new(Type::Untyped), bind };
    }
    let mut params: Vec<(String, Type)> = Vec::new();
    let mut set = |n: String, t: Type| match params.iter_mut().find(|(k, _)| *k == n) {
        Some(slot) => slot.1 = t,
        None => params.push((n, t)),
    };
    let mut index = 0;
    for (t, n) in f.required.into_iter().chain(f.optional).chain(f.rest).chain(f.trailing) {
        set(n.unwrap_or(format!("arg{index}")), t);
        index += 1;
    }
    for (n, t) in f.req_kw.into_iter().chain(f.opt_kw) {
        set(n, t);
        index += 1;
    }
    if let Some((t, n)) = f.rest_kw {
        set(n.unwrap_or(format!("arg_{index}")), t);
    }
    Type::Proc { params, returns: Box::new(f.returns), bind }
}

/// Whether a quoted name or a symbol key reads as an identifier.
fn plain(name: &str) -> bool {
    ident(name, 0).is_some_and(|end| matches!(&name[end..], "" | "?" | "!"))
}

/// `rbs_unquote_string`: a quoted token's content.
fn unquote(s: &str) -> String {
    let double = s.starts_with('"');
    let b = &s.as_bytes()[1..s.len() - 1];
    let mut out: Vec<u8> = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let Some(&next) = b.get(i + 1).filter(|_| b[i] == b'\\') else {
            out.push(b[i]);
            i += 1;
            continue;
        };
        if !double {
            let escape = matches!(next, b'\'' | b'\\');
            out.push(if escape { next } else { b'\\' });
            i += 1 + usize::from(escape);
            continue;
        }
        // The value (`weight` per place) and count of the digits.
        let digits = |from: usize, max: usize, radix: u32, weight: u32| {
            let digit = |c: &u8| char::from(*c).to_digit(radix);
            b[from..].iter().take(max).map_while(digit).fold((0u32, 0), |(v, n), d| (v * weight + d, n + 1))
        };
        match next {
            b'0'..=b'9' => {
                let (v, n) = digits(i + 1, 3, 10, 8);
                out.push(v as u8);
                i += 1 + n;
            }
            b'x' if i + 3 < b.len() => {
                let (v, n) = digits(i + 2, 2, 16, 16);
                out.push(v as u8);
                i += 2 + n.max(1);
            }
            b'u' if i + 5 < b.len() => {
                let (v, _) = digits(i + 2, 4, 16, 16);
                out.extend(char::from_u32(v).unwrap_or('\u{fffd}').to_string().bytes());
                i += 6;
            }
            _ => {
                let c = match next {
                    b'a' => 7,
                    b'b' => 8,
                    b'e' => 27,
                    b'f' => 12,
                    b'n' => b'\n',
                    b'r' => b'\r',
                    b's' => b' ',
                    b't' => b'\t',
                    b'v' => 11,
                    b'"' | b'\'' | b'\\' => next,
                    // The backslash alone becomes a NUL.
                    _ => {
                        out.push(0);
                        i += 1;
                        continue;
                    }
                };
                out.push(c);
                i += 2;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rbi(s: &str) -> String {
        parse_type(s).map_or_else(|e| format!("{e:?}"), |(t, odd)| if odd { "odd".to_string() } else { t.to_rbi() })
    }

    #[test]
    fn types() {
        for (rbs, sorbet) in [
            ("{ a: Integer, ?b: String }", "{ a: Integer, b: ::T.nilable(String) }"),
            ("{ \"a\" => 1, :b => :c }", "{ \"a\" => Integer, b: Symbol }"),
            ("{ a: 1, a: 2 }", "Syntax"),
            ("true | false", "::T::Boolean"),
            ("Foo::bar_baz", "Foo::BarBaz"),
            ("^(?) -> void", "::T.proc.params(arg0: ::T.untyped).returns(::T.untyped)"),
            ("^(Integer) [self: Foo] -> void", "::T.proc.bind(Foo).params(arg0: Integer).void"),
            ("singleton(Foo)[Bar]", "::T.class_of(Foo)[Bar]"),
            ("Array[void]", "::T::Array[void]"),
            ("[void]", "Syntax"),
            ("Integer foo", "Integer"),
            ("Array[]", "Array"),
            ("_Each[Integer]", "::T.untyped"),
            ("void?", "Syntax"),
            ("{ :\"a b\" => Integer }", "odd"),
            ("{ :\"a\" => Integer }", "{ a: Integer }"),
            ("{ :\"a b\" => Integer, 1 }", "Syntax"),
            ("{ :% => Integer }", "odd"),
            ("{ :/ => Integer }", "odd"),
            ("{ :` => Integer }", "odd"),
            ("^(untyped `a: system(1)`) -> void", "odd"),
            ("{ `a`: Integer }", "odd"),
            ("^(`a`: Integer) -> void", "odd"),
            ("^(?`a`: Integer) -> void", "odd"),
        ] {
            assert_eq!(rbi(rbs), sorbet, "{rbs}");
        }
        assert_eq!(parse_type(&"(".repeat(100_000)), Err(Fail::Unsupported));
        assert_eq!(parse_type(&"^() -> ".repeat(100_000)), Err(Fail::Unsupported));
    }

    #[test]
    fn comments_inside() {
        assert_eq!(inner_comments("(\"#\", # one\n Integer) # two"), ["# one", "# two"]);
    }
}
