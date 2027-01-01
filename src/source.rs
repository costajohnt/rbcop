//! A file's text in RuboCop's terms: lines, offsets, comments and lexer tokens.

use std::cell::OnceCell;
use std::ffi::c_void;

/// A Prism `PM_TOKEN_*` value (bindgen's enum type: u32, or i32 under MSVC).
pub type TokenKind = ruby_prism_sys::pm_token_type_t;

/// One lexer token. `kind` is a Prism `PM_TOKEN_*` value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct Comment {
    pub start: usize,
    pub end: usize,
    /// `=begin`/`=end` block rather than `#`.
    pub embdoc: bool,
}

pub struct Source<'a> {
    pub path: &'a str,
    /// Source with CRLF normalised to LF (what parser and every cop see).
    pub text: &'a str,
    /// The file as read (ProcessedSource#raw_source), CRLF intact. Offsets refer to `text`.
    pub raw_text: &'a str,
    line_starts: Vec<usize>,
    /// Lines without newlines, stopping before a trailing `__END__` section (ProcessedSource#lines).
    pub lines: Vec<&'a str>,
    pub comments: Vec<Comment>,
    /// Prism grammar version the file was parsed with (see config::target_ruby::prism_version).
    pub version: &'static str,
    /// Target below Ruby 3.3: RuboCop parses with the parser gem, which accepts a few things Prism
    /// rejects (`runner::tolerated`).
    pub parser_gem: bool,
    /// AllCops/TargetRubyVersion (set by the runner).
    pub target_ruby: f64,
    /// Magic comment says binary/ASCII-8BIT: Ruby counts columns in bytes (see `binary_encoding`).
    pub binary: bool,
    /// A binary source with bytes that are no UTF-8 (`lossless`).
    raw_bytes: bool,
    tokens: OnceCell<Vec<Token>>,
    lex_tokens: OnceCell<Vec<Token>>,
    /// variable_force's tree of the program, built once for the cops that walk it.
    pub(crate) variable_tree: OnceCell<crate::helpers::variable_force::Tree>,
    /// parser_tokens::translated, which a dozen cops ask for.
    pub(crate) translated_tokens: OnceCell<Vec<Token>>,
    /// parse_warnings::warnings (a second parse), shared by the cops that need it.
    pub(crate) parse_warnings: OnceCell<Vec<crate::helpers::parse_warnings::Warning>>,
    /// Where lexing stops: the end, or an indented `__END__` the parser gem ends the input at
    /// (runner::parse_for_target; Prism would lex past it).
    lex_end: usize,
    /// The bytes `runner::parse_for_target`'s copy changed (offset, new byte): lexed with them, so
    /// the tokens agree with the parse.
    pub lex_edits: Vec<(usize, u8)>,
    /// Below 2.7, `syntax::legacy_numbered_sends`.
    pub numbered_sends: Vec<usize>,
    /// Below 3.3, in a file with a `\` line continuation: the offsets of the parser gem's tNL
    /// tokens (`legacy_syntax::newline_offsets`), whose lines count as code for CommentConfig.
    pub gem_newlines: Vec<usize>,
    /// Below 3.3: trailing comments with no tNL after them in the parser gem's token stream
    /// (legacy_syntax::comments_without_newline), by start offset.
    pub gem_silent_comments: Vec<usize>,
    /// The program the cops run on (set by runner::analyze): node_equality finds nodes by range in it.
    pub root: Option<ruby_prism::Node<'a>>,
    /// `root`'s nodes by range (node_equality::node_at).
    nodes_by_range:
        OnceCell<std::collections::HashMap<(usize, usize), ruby_prism::Node<'static>, crate::config::FnvBuild>>,
}

impl<'a> Source<'a> {
    /// The target when the parser gem parses it (below 3.3), for checks of the target's grammar.
    pub fn legacy(&self) -> Option<f64> {
        self.parser_gem.then_some(self.target_ruby)
    }

    /// The processed source's file name: TargetFinder's expanded absolute path (`.`/`..` folded,
    /// symlinks kept), which RuboCop uses for `__FILE__` and in cop error/warning locations.
    pub fn absolute_path(&self) -> String {
        crate::config::ruby_path(&crate::config::expand_path(std::path::Path::new(self.path), &crate::config::cwd()))
    }

    pub fn new(
        path: &'a str,
        text: &'a str,
        comments: Vec<Comment>,
        data_start: Option<usize>,
        version: &'static str,
    ) -> Self {
        let mut line_starts = vec![0];
        line_starts.extend(text.match_indices('\n').map(|(i, _)| i + 1));
        let mut lines: Vec<&str> = text.split('\n').collect();
        let mut src = Source {
            path,
            text,
            raw_text: text,
            line_starts,
            lines: Vec::new(),
            comments,
            version,
            parser_gem: false,
            target_ruby: 3.4,
            binary: binary_encoding(text),
            raw_bytes: binary_encoding(text) && !text.is_ascii() && has_raw_byte(text),
            tokens: OnceCell::new(),
            lex_tokens: OnceCell::new(),
            variable_tree: OnceCell::new(),
            translated_tokens: OnceCell::new(),
            parse_warnings: OnceCell::new(),
            lex_edits: Vec::new(),
            numbered_sends: Vec::new(),
            gem_newlines: Vec::new(),
            gem_silent_comments: Vec::new(),
            root: None,
            nodes_by_range: OnceCell::new(),
            lex_end: data_start.filter(|&d| !text[d..].starts_with("__END__")).unwrap_or(text.len()),
        };
        // ProcessedSource#lines stops at `__END__` only after the last token; with no tokens at
        // all (nothing but whitespace before it) it keeps every line, and an indented `__END__`
        // (the parser gem's data marker below 3.3) is not the `__END__` line it looks for. Its
        // buffer has no BOM (#521). The line must be `__END__` alone (its buffer turned `\r\n` into
        // `\n`): after `__END__\0` the lines go on, though the parser gem stops there (#586).
        if let Some(off) = data_start
            && matches!(lines.get(src.line_of(off) - 1), Some(&("__END__" | "__END__\r")))
            && !text[..off].trim_start_matches('\u{feff}').bytes().all(|b| b" \t\r\n\x0b\x0c".contains(&b))
        {
            lines.truncate(src.line_of(off) - 1);
        }
        src.lines = lines;
        src
    }

    /// The node of `root` at exactly `range` (see node_equality::index).
    pub fn node_at(&self, range: (usize, usize)) -> Option<&ruby_prism::Node<'a>> {
        let root = self.root.as_ref()?;
        self.nodes_by_range.get_or_init(|| crate::helpers::node_equality::index(root)).get(&range)
    }

    /// Whether the `_N` local read at `start` is the parser gem's `(send nil :_N)` (below 2.7).
    pub fn numbered_send(&self, start: usize) -> bool {
        self.numbered_sends.binary_search(&start).is_ok()
    }

    /// Up to 2.5, whether a lonely `else` the parse blanked out (`runner::useless_elses`) lies
    /// between `from` and `last`, outside each of `stmts` (a body's statements, `last` among them):
    /// the parser gem's tree has the statements after it in a `begin` of their own, the body's last
    /// value (#630).
    pub fn after_lonely_else(&self, from: usize, stmts: &[ruby_prism::Node], last: &ruby_prism::Node) -> bool {
        let to = last.location().start_offset();
        self.lex_edits.iter().any(|&(o, b)| {
            (from..to).contains(&o)
                && matches!(b, b' ' | b';')
                && self.text.as_bytes()[o..].starts_with(b"else")
                && !stmts.iter().any(|s| (s.location().start_offset()..s.location().end_offset()).contains(&o))
        })
    }

    /// 1-based line containing byte offset.
    pub fn line_of(&self, off: usize) -> usize {
        self.line_starts.partition_point(|&s| s <= off)
    }

    /// Byte offset where 1-based `line` starts.
    pub fn line_start(&self, line: usize) -> usize {
        self.line_starts[line - 1]
    }

    /// 0-based character column of byte offset (RuboCop's `column`).
    pub fn column(&self, off: usize) -> usize {
        self.char_len(&self.text[self.line_start(self.line_of(off))..off])
    }

    /// Ruby's `String#length` of a piece of this source: bytes in a binary source.
    pub fn char_len(&self, s: &str) -> usize {
        char_len(self.binary, s)
    }

    /// The byte offset `n` characters after `from`, at most the end of the text. In a binary source
    /// it may fall inside a UTF-8 character: not one to slice or edit at.
    pub fn advance(&self, from: usize, n: usize) -> usize {
        if self.raw_bytes {
            // Bytes used as character indexes (`shown_range`) can point inside a character.
            let (mut from, mut left) = (from, n);
            while left > 0 && !self.text.is_char_boundary(from) {
                (from, left) = (from + 1, left - 1);
            }
            for (i, c) in self.text.get(from..).unwrap_or("").char_indices() {
                let len = char_len(true, c.encode_utf8(&mut [0; 4]));
                if left < len {
                    return from + i + left;
                }
                left -= len;
            }
            return self.text.len();
        }
        if self.binary {
            return (from + n).min(self.text.len());
        }
        self.text[from..].char_indices().nth(n).map_or(self.text.len(), |(i, _)| from + i)
    }

    /// Number of physical lines (a trailing newline starts one more, empty line).
    pub fn line_count(&self) -> usize {
        self.line_starts.len()
    }

    pub fn slice(&self, start: usize, end: usize) -> &'a str {
        &self.text[start..end]
    }

    /// The end of the one-character range at `start` (`source_range(buffer, line, 0)`, `resize(1)`):
    /// a byte in a binary source, so it may fall inside a UTF-8 character. Not one to slice or edit at.
    pub fn char_end(&self, start: usize) -> usize {
        start + self.text[start..].chars().next().filter(|_| !self.binary).map_or(1, char::len_utf8)
    }

    /// Prism lexer tokens in source order (rubocop-ast's `sorted_tokens`), computed on first use
    /// (below 3.3 only cops that need tokens pay for a second parse; from 3.3 the runner's parse
    /// supplies them, `set_lex_tokens`).
    pub fn tokens(&self) -> &[Token] {
        self.tokens.get_or_init(|| {
            let mut tokens = self.lex_tokens().to_vec();
            tokens.sort_by_key(|t| (t.start, t.end));
            tokens
        })
    }

    /// The same tokens in lexer order (`processed_source.tokens`): a heredoc's body follows its
    /// opening token, before the rest of the opening line.
    pub fn lex_tokens(&self) -> &[Token] {
        self.lex_tokens.get_or_init(|| {
            let mut copy = self.text.as_bytes()[..self.lex_end].to_vec();
            for &(o, b) in &self.lex_edits {
                if let Some(c) = copy.get_mut(o) {
                    *c = b;
                }
            }
            let mut tokens = lex(&copy, self.version, !self.binary);
            // Below 3.3 the parser gem's tIDENTIFIER (`Ж`, as `runner::parse_for_target` parses it).
            if self.parser_gem {
                for t in tokens.iter_mut().filter(|t| t.kind == ruby_prism_sys::PM_TOKEN_CONSTANT) {
                    if crate::legacy_syntax::non_ascii_constant_start(&self.text[t.start..]).is_some() {
                        t.kind = ruby_prism_sys::PM_TOKEN_IDENTIFIER;
                    }
                }
                // `def self&.foo`, parsed as `def self .foo` (#492): the `&.` token.
                for t in tokens.iter_mut().filter(|t| t.kind == ruby_prism_sys::PM_TOKEN_DOT && t.start > 0) {
                    if self.lex_edits.contains(&(t.start - 1, b' ')) && self.text.as_bytes()[t.start - 1] == b'&' {
                        (t.start, t.kind) = (t.start - 1, ruby_prism_sys::PM_TOKEN_AMPERSAND_DOT);
                    }
                }
            }
            tokens
        })
    }

    /// `lex_tokens` from a parse of this text with the same version and encoding (the runner's,
    /// from 3.3, where the text is lexed unedited and to its end).
    pub fn set_lex_tokens(&self, tokens: &[ruby_prism::Token]) {
        static KINDS: std::sync::LazyLock<std::collections::HashMap<usize, TokenKind>> =
            std::sync::LazyLock::new(|| {
                (ruby_prism_sys::PM_TOKEN_EOF..ruby_prism_sys::PM_TOKEN_MAXIMUM)
                    // SAFETY: pm_token_type_name returns a static C string for every token type.
                    .map(|k| (unsafe { pm_token_type_name(k) } as usize, k))
                    .collect()
            });
        if self.lex_end != self.text.len() || !self.lex_edits.is_empty() {
            return;
        }
        let tokens = tokens
            .iter()
            .filter(|t| t.kind != "EOF")
            .map(|t| Token { kind: KINDS[&(t.kind.as_ptr() as usize)], start: t.start, end: t.end })
            .collect();
        let _ = self.lex_tokens.set(tokens);
    }

    /// Comment that starts on `line`, if any.
    pub fn comment_on_line(&self, line: usize) -> Option<&Comment> {
        // Comments are in source order: the first one at or after the line's start (#388).
        let from = *self.line_starts.get(line.checked_sub(1)?)?;
        self.comments.get(self.comments.partition_point(|c| c.start < from)).filter(|c| self.line_of(c.start) == line)
    }

    /// Comments starting on 1-based lines `start..end`, found by binary search (comments are in
    /// source order), so per-node callers stay linear in a file with many comments.
    pub fn comments_in_lines(&self, start: usize, end: usize) -> &[Comment] {
        let from = |line: usize| match line {
            0 => 0,
            l => self.line_starts.get(l - 1).copied().unwrap_or(usize::MAX),
        };
        let lo = self.comments.partition_point(|c| c.start < from(start));
        let hi = self.comments.partition_point(|c| c.start < from(end));
        &self.comments[lo..hi.max(lo)]
    }

    /// True if the text before `off` on its line is only (Ruby, ASCII) whitespace.
    pub fn begins_its_line(&self, off: usize) -> bool {
        self.text[self.line_start(self.line_of(off))..off].bytes().all(crate::helpers::parser_tokens::is_ruby_space)
    }
}

struct LexState {
    base: *const u8,
    tokens: Vec<Token>,
}

unsafe extern "C" fn on_token(
    data: *mut c_void,
    _parser: *mut ruby_prism_sys::pm_parser_t,
    token: *mut ruby_prism_sys::pm_token_t,
) {
    // SAFETY: `data` is the LexState passed to pm_parser_init below, alive for the whole parse;
    // token pointers point into the source buffer that starts at `base`.
    unsafe {
        let state = &mut *(data as *mut LexState);
        let t = &*token;
        state.tokens.push(Token {
            kind: t.type_,
            start: t.start.offset_from(state.base) as usize,
            end: t.end.offset_from(state.base) as usize,
        });
    }
}

unsafe extern "C" {
    // Exported by libprism but missing from ruby-prism-sys's generated bindings.
    fn pm_options_version_set(options: *mut ruby_prism_sys::pm_options_t, version: *const u8, length: usize) -> bool;
    fn pm_options_free(options: *mut ruby_prism_sys::pm_options_t);
    fn pm_token_type_name(token_type: ruby_prism_sys::pm_token_type_t) -> *const std::ffi::c_char;
    fn pm_options_partial_script_set(options: *mut ruby_prism_sys::pm_options_t, partial_script: bool);
}

/// Tokens in source order, as Prism's own `Prism.lex` produces them (via the parser's lex callback).
fn lex(source: &[u8], version: &str, encoding_locked: bool) -> Vec<Token> {
    use ruby_prism_sys::*;
    let mut state = LexState { base: source.as_ptr(), tokens: Vec::new() };
    // SAFETY: mirrors ruby_prism::parse_with_version: the parser is initialised, used and freed
    // here, and the options, callback struct and state outlive the parse.
    unsafe {
        let mut options = std::mem::MaybeUninit::<pm_options_t>::zeroed().assume_init();
        pm_options_version_set(&mut options, version.as_ptr(), version.len());
        options.encoding_locked = encoding_locked;
        pm_options_partial_script_set(&mut options, true);
        let parser = Box::into_raw(Box::new(std::mem::MaybeUninit::<pm_parser_t>::uninit())) as *mut pm_parser_t;
        pm_parser_init(parser, source.as_ptr(), source.len(), &options);
        let mut callback =
            pm_lex_callback_t { data: &mut state as *mut LexState as *mut c_void, callback: Some(on_token) };
        (*parser).lex_callback = &mut callback;
        let node = pm_parse(parser);
        pm_node_destroy(parser, node);
        pm_parser_free(parser);
        pm_options_free(&mut options);
        drop(Box::from_raw(parser as *mut std::mem::MaybeUninit<pm_parser_t>));
    }
    let mut tokens = state.tokens;
    tokens.retain(|t| t.kind != ruby_prism_sys::PM_TOKEN_EOF);
    tokens
}

static ENCODING_RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    // Ruby `\s` is ASCII.
    regex::Regex::new(r"[\t\n\x0B\x0C\r #](?:en)?coding[\t\n\x0B\x0C\r ]*[:=][\t\n\x0B\x0C\r ]*(?:(utf8-mac)|([A-Za-z0-9_-]+?)(?:-unix|-dos|-mac)|([A-Za-z0-9_-]+))")
        .unwrap()
});

/// `String#length`: bytes for a binary string, else characters.
pub fn char_len(binary: bool, s: &str) -> usize {
    match binary {
        true if s.is_ascii() => s.len(),
        true => s.chars().map(|c| if raw_byte(c).is_some() { 1 } else { c.len_utf8() }).sum(),
        false => s.chars().count(),
    }
}

/// The byte a character of a binary source's text stands for (`lossless`).
fn raw_byte(c: char) -> Option<u8> {
    matches!(c, '\u{f780}'..='\u{f7ff}').then_some(c as u8)
}

/// A piece of a binary source's text has a byte that is no UTF-8.
pub fn has_raw_byte(piece: &str) -> bool {
    piece.chars().any(|c| raw_byte(c).is_some())
}

/// A source's text. In a binary source each byte that is no UTF-8 becomes a private-use character
/// (U+F780 to U+F7FF, so three bytes) that counts as one byte; `original` gives the bytes back.
/// Err (the bytes) for any other source with such a byte, or a text that has one of these characters.
pub fn lossless(bytes: Vec<u8>) -> Result<String, Vec<u8>> {
    let lossy = String::from_utf8_lossy(&bytes);
    let binary = binary_encoding(&lossy);
    let clash = binary && !lossy.is_ascii() && has_raw_byte(&lossy);
    if clash {
        return Err(bytes);
    }
    match String::from_utf8(bytes) {
        Ok(text) => Ok(text),
        Err(e) if binary => Ok(raw_text(e.as_bytes())),
        Err(e) => Err(e.into_bytes()),
    }
}

/// The text of bytes `lossless` refused, which is only inspected. In a binary source its characters
/// that would stand for a byte are U+FFFD too: nothing may take them for one.
pub fn lossy(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    if binary_encoding(&text) { displayed(&text) } else { text.into_owned() }
}

/// Bytes as a piece of a binary source's text (`lossless`).
pub fn raw_text(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len());
    for chunk in bytes.utf8_chunks() {
        text.push_str(chunk.valid());
        text.extend(chunk.invalid().iter().map(|&b| char::from_u32(0xF700 + b as u32).unwrap()));
    }
    text
}

/// The bytes of a `lossless` text.
pub fn original(text: &str) -> std::borrow::Cow<'_, [u8]> {
    if !binary_encoding(text) || !has_raw_byte(text) {
        return text.as_bytes().into();
    }
    original_bytes(text).into()
}

/// Whether `original` would give `corrected` other bytes than its characters stand for in `text`,
/// which it corrects: the magic comment that makes a source binary was moved off its line, or onto it.
pub fn misreads_raw_bytes(text: &str, corrected: &str) -> bool {
    binary_encoding(text) != binary_encoding(corrected) && has_raw_byte(corrected)
}

/// `original` for a piece of a binary source's text.
pub fn original_bytes(piece: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(piece.len());
    for c in piece.chars() {
        match raw_byte(c) {
            Some(b) => bytes.push(b),
            None => bytes.extend(c.encode_utf8(&mut [0; 4]).as_bytes()),
        }
    }
    bytes
}

/// A piece of a binary source's text for display: its invalid bytes read U+FFFD.
pub fn displayed(piece: &str) -> String {
    piece.chars().map(|c| if raw_byte(c).is_some() { '\u{fffd}' } else { c }).collect()
}

/// A piece of a binary source's text for the formatters: each invalid byte as one character from
/// U+10FF80 to U+10FFFF, which `printed` turns back into the byte. Not `lossless`'s characters:
/// formatter text also has paths and other files' sources, where icon fonts use those.
pub fn marked(piece: &str) -> String {
    piece.chars().map(|c| raw_byte(c).map_or(c, |b| char::from_u32(0x10_FF00 + b as u32).unwrap())).collect()
}

/// The byte a character of `marked` text stands for.
fn marked_byte(c: char) -> Option<u8> {
    (c >= '\u{10ff80}').then_some(c as u8)
}

/// `marked` text as it is written out.
pub fn printed(text: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(text.len());
    for c in text.chars() {
        match marked_byte(c) {
            Some(b) => bytes.push(b),
            None => bytes.extend(c.encode_utf8(&mut [0; 4]).as_bytes()),
        }
    }
    bytes
}

/// `marked` text for a format that must be UTF-8: each byte as U+FFFD.
pub fn readable(text: &str) -> String {
    text.chars().map(|c| if marked_byte(c).is_some() { '\u{fffd}' } else { c }).collect()
}

/// CachedData#encode_to_utf8 for a piece of a binary source's text: String#scrub, U+FFFD for what is
/// no UTF-8 (one for a truncated character).
pub fn scrubbed(piece: &str) -> String {
    String::from_utf8_lossy(&original_bytes(piece)).into_owned()
}

/// Parser::Source::Buffer.recognize_encoding: the magic comment on the first line (the second
/// after a shebang) names the source encoding. For binary (ASCII-8BIT) sources Ruby's String#length
/// counts bytes, so every column RuboCop reports is a byte offset.
pub fn binary_encoding(text: &str) -> bool {
    magic_encoding(text)
        .is_some_and(|name| name.eq_ignore_ascii_case("binary") || name.eq_ignore_ascii_case("ascii-8bit"))
}

/// The encoding named by the magic comment, if any.
fn magic_encoding(text: &str) -> Option<&str> {
    // recognize_encoding: a BOM means UTF-8 whatever the comment says.
    if text.starts_with('\u{feff}') {
        return None;
    }
    // `\A(.*)\n?(.*\n)?`: the second line counts only when a newline ends it; the comment must
    // start the line.
    let (first, rest) = text.split_once('\n').unwrap_or((text, ""));
    let line = if first.starts_with("#!") { rest.split_once('\n')?.0 } else { first };
    if !line.starts_with('#') {
        return None;
    }
    let c = ENCODING_RE.captures(line)?;
    // `utf8-mac` (lowercase) is special-cased before the emacs suffix is chewed.
    Some(c.get(1).or_else(|| c.get(2)).or_else(|| c.get(3))?.as_str())
}

/// What Parser::Source::Buffer#source= makes of a file's bytes.
pub enum Reencoded {
    /// Inspected as read: no magic comment, UTF-8 or binary, or an encoding without a table
    /// (docs/known-gaps.md).
    AsIs(Vec<u8>),
    /// Transcoded to UTF-8 from the encoding the magic comment names (reencode_string).
    Text(String),
    /// The bytes and Lint/Syntax's beautified message: an unknown encoding name
    /// (`Unknown encoding name - bogus.`) or Ruby's transcoding error (`"\xe3" on us-ascii.`).
    /// RuboCop runs no cop and corrects nothing.
    Error(Vec<u8>, String),
}

/// Parser::Source::Buffer.reencode_string (recognize_encoding's Encoding.find, then String#encode).
pub fn reencode(bytes: Vec<u8>) -> Reencoded {
    // recognize_encoding reads the first two lines whatever their length (a long shebang line
    // still leaves the comment on line 2); nothing after them can matter.
    let mut newlines = bytes.iter().enumerate().filter(|&(_, &b)| b == b'\n').map(|(i, _)| i + 1);
    let two_lines = newlines.nth(1).unwrap_or(bytes.len());
    let head = String::from_utf8_lossy(&bytes[..two_lines]);
    let Some(name) = magic_encoding(&head).map(str::to_string) else { return Reencoded::AsIs(bytes) };
    let Some(enc) = crate::encoding::find(&name) else {
        // Encoding.find("internal") is nil (no default internal encoding): nothing is transcoded.
        if name.eq_ignore_ascii_case("internal") {
            return Reencoded::AsIs(bytes);
        }
        return Reencoded::Error(bytes, format!("Unknown encoding name - {}.", name.to_ascii_lowercase()));
    };
    match enc.decode(&bytes) {
        None => Reencoded::AsIs(bytes),
        Some(Ok(text)) => Reencoded::Text(text),
        Some(Err(message)) => Reencoded::Error(bytes, beautify(&message)),
    }
}

/// Lint/Syntax#beautify_message: String#capitalize and a final period.
pub fn beautify(message: &str) -> String {
    let lower = message.to_lowercase();
    let mut chars = lower.chars();
    let mut out: String = chars.next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
    out.extend(chars);
    if !out.ends_with('.') {
        out.push('.');
    }
    out
}

/// Parser::Source::Buffer#source=: a source without a BOM or a magic comment naming another
/// encoding is UTF-8 (ProcessedSource forces it), and one that is not valid UTF-8 raises
/// EncodingError, which RuboCop reports as Lint/Syntax.
pub fn must_be_utf8(text: &str) -> bool {
    text.starts_with('\u{feff}')
        || magic_encoding(text).is_none_or(|n| crate::encoding::find(n).is_some_and(|e| e.is_utf8()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_survive_the_round_trip() {
        for bytes in [&b"# encoding: binary\n'\xE9\xC3\xA9'\n"[..], b"# encoding: binary\n'\xC3\xA9'\n", b"x\n"] {
            assert_eq!(*original(&lossless(bytes.to_vec()).unwrap()), *bytes);
        }
        // A character that stands for a byte is refused, valid as it is.
        let own = "# encoding: binary\n'\u{f7e9}'\n".as_bytes().to_vec();
        assert_eq!(lossy(&own), "# encoding: binary\n'\u{fffd}'\n");
        assert_eq!(lossy("'\u{f7e9}'\n".as_bytes()), "'\u{f7e9}'\n");
        assert_eq!(lossless(own.clone()), Err(own));
        assert!(lossless(b"'\xE9'\n".to_vec()).is_err());
        assert_eq!(lossless("'\u{f7e9}'\n".as_bytes().to_vec()).unwrap(), "'\u{f7e9}'\n");
    }

    #[test]
    fn marked_bytes_are_printed() {
        let bytes: Vec<u8> = b"# encoding: binary\n\xC3\xA9".iter().copied().chain(0x80..=0xFF).collect();
        let text = marked(&lossless(bytes.clone()).unwrap());
        assert_eq!(printed(&text), bytes);
        // One character, so one column, for each byte.
        assert_eq!(text.chars().count(), bytes.len() - 1);
        assert_eq!(readable(&text), format!("# encoding: binary\n\u{e9}{}", "\u{fffd}".repeat(128)));
        assert_eq!(printed("\u{f7e3}\u{fffd}"), "\u{f7e3}\u{fffd}".as_bytes());
        assert_eq!(scrubbed(&raw_text(b"\xE3\x81 \xFF")), "\u{fffd} \u{fffd}");
    }

    #[test]
    fn lexer_order_puts_heredoc_bodies_after_their_opener() {
        use ruby_prism_sys::*;
        let src = Source::new("t.rb", "x <<-EOT, 1\n  a\nEOT\n", Vec::new(), None, "3.4");
        let kinds: Vec<TokenKind> = src.lex_tokens().iter().map(|t| t.kind).collect();
        let want = [
            PM_TOKEN_IDENTIFIER,
            PM_TOKEN_HEREDOC_START,
            PM_TOKEN_STRING_CONTENT,
            PM_TOKEN_HEREDOC_END,
            PM_TOKEN_COMMA,
            PM_TOKEN_INTEGER,
            PM_TOKEN_NEWLINE,
        ];
        assert_eq!(kinds, want);
        assert!(src.tokens().windows(2).all(|w| w[0].start <= w[1].start));
    }

    #[test]
    fn main_parse_tokens_match_the_lexer_parse() {
        let text = "x <<-EOT, 1\n  a #{b}\nEOT\ndef f = yield\n%w[a b].map { _1 } # c\n=begin\n=end\n__END__\nd\n";
        let lexed = Source::new("t.rb", text, Vec::new(), None, "3.4");
        let given = Source::new("t.rb", text, Vec::new(), None, "3.4");
        let (_, tokens) = ruby_prism::parse_with_version_and_tokens(text.as_bytes(), "3.4", true, false);
        given.set_lex_tokens(&tokens);
        assert_eq!(given.lex_tokens.get().unwrap(), lexed.lex_tokens());
    }

    // A binary search over the comments, which are in source order (#388).
    #[test]
    fn comment_on_line() {
        let text = "a # one\nb\n# two\nc # three";
        let comments = [(2, 7), (10, 15), (18, 25)].map(|(start, end)| Comment { start, end, embdoc: false });
        let src = Source::new("t.rb", text, Vec::from(comments), None, "3.4");
        let starts: Vec<Option<usize>> = (0..=5).map(|l| src.comment_on_line(l).map(|c| c.start)).collect();
        assert_eq!(starts, [None, Some(2), None, Some(10), Some(18), None]);
    }

    // Same answer as the linear `line_of` filter it replaced (#789), for every line range.
    #[test]
    fn comments_in_lines() {
        let text = "a # one\nb\n# two\nc # three";
        let comments = [(2, 7), (10, 15), (18, 25)].map(|(start, end)| Comment { start, end, embdoc: false });
        let src = Source::new("t.rb", text, Vec::from(comments), None, "3.4");
        for s in 0..=6 {
            for e in 0..=6 {
                let want: Vec<usize> =
                    src.comments.iter().filter(|c| (s..e).contains(&src.line_of(c.start))).map(|c| c.start).collect();
                let got: Vec<usize> = src.comments_in_lines(s, e).iter().map(|c| c.start).collect();
                assert_eq!(got, want, "lines {s}..{e}");
            }
        }
    }
}
