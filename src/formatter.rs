//! Output formats. Each is byte-identical to the RuboCop 1.93.0 formatter of the same name.
//!
//! Formatters receive RuboCop's events (started / file_started / file_finished / finished) and
//! write into a String per event; `Set` forwards that text to each formatter's sink, so several
//! formatters sharing stdout interleave exactly as RuboCop's do.

mod report;
mod text;
mod todo;
pub mod yaml;

pub use todo::DEFAULT_MAXIMUM_EXCLUSION_ITEMS;

pub use report::{hash_for_offense, hash_for_problems, json, problem_counts, ruby_platform};

use crate::config::{Resolved, relative_path};
use crate::cop::{Offense, Severity};
use std::borrow::Cow;
use std::collections::HashMap;
use std::fs::File;
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Offense#status. rbcop does not autocorrect yet, so only Uncorrected/Unsupported occur today;
/// the others are rendered like RuboCop renders them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Unsupported,
    Uncorrected,
    Corrected,
    CorrectedWithTodo,
    Disabled,
    Todo,
}

impl Status {
    pub fn correctable(self) -> bool {
        !matches!(self, Status::Unsupported | Status::Disabled)
    }
    pub fn corrected(self) -> bool {
        matches!(self, Status::Corrected | Status::CorrectedWithTodo)
    }
    pub fn disabled(self) -> bool {
        matches!(self, Status::Disabled | Status::Todo)
    }
}

/// An offense as formatters see it (RuboCop::Cop::Offense): positions in characters, message
/// already annotated (cop name, details, style guide links).
#[derive(Clone, Debug)]
pub struct Off {
    pub severity: Severity,
    pub cop: &'static str,
    pub message: String,
    pub status: Status,
    /// 1-based.
    pub line: usize,
    /// 0-based, in characters.
    pub column: usize,
    pub last_line: usize,
    /// 0-based column of the range's end.
    pub last_column: usize,
    /// Range length in characters.
    pub length: usize,
    /// The source is binary (`source::binary_encoding`); with `printed_offenses` its bytes that are
    /// no UTF-8 are `source::marked`.
    pub binary: bool,
    /// The first line of the range, without its newline.
    pub source_line: Arc<str>,
    /// `add_global_offense`: the location is Offense::NO_LOCATION, a PseudoSourceRange.
    pub global: bool,
    /// Offense#justification: the suppressing directive's reason.
    pub justification: Option<String>,
    /// `Offense::edits` (`--lsp`).
    pub edits: Option<Vec<(usize, usize, String)>>,
    /// Offense#corrections, located: `edits` in lines and characters.
    pub corrections: Vec<Edit>,
    /// `edits` merged into one replacement, for `-f rdjson`'s suggestion.
    pub merged_correction: Option<MergedCorrection>,
}

/// Offense::Correction with JSONFormatter#hash_for_edit_range's location: 1-based lines,
/// 1-based start column, end column as `real_last_column`; positions in characters.
#[derive(Clone, Debug)]
pub struct Edit {
    pub start_line: usize,
    pub start_column: usize,
    pub last_line: usize,
    pub last_column: usize,
    pub begin_pos: usize,
    pub end_pos: usize,
    pub replacement: String,
}

/// Offense#corrector's replacements as one: the range from the first edit's start to the last
/// edit's end (1-based lines, 0-based columns in characters) and the text that replaces it, the
/// source between the edits kept (RdjsonFormatter#determine_merged_range and
/// #build_corrected_text, scripts/rdjson_formatter.rb).
#[derive(Clone, Debug)]
pub struct MergedCorrection {
    pub line: usize,
    pub column: usize,
    pub last_line: usize,
    pub last_column: usize,
    pub text: String,
}

impl Off {
    pub fn real_column(&self) -> usize {
        self.column + 1
    }
    pub fn real_last_column(&self) -> usize {
        if self.last_column == 0 { 1 } else { self.last_column }
    }
    pub fn single_line(&self) -> bool {
        self.line == self.last_line
    }
    /// Offense#highlighted_area as a char range of `source_line`.
    pub fn highlight(&self) -> (usize, usize) {
        let n = self.source_line.chars().count();
        let len = if self.single_line() {
            self.last_column.saturating_sub(self.column)
        } else {
            n.saturating_sub(self.column)
        };
        let begin = self.column.min(n);
        (begin, (self.column + len).min(n).max(begin))
    }
    /// What is before the highlighted area and the area itself, as Unicode::DisplayWidth measures
    /// them: a binary line is cut at bytes, and a piece that is then no UTF-8 has U+FFFD for every
    /// byte past ASCII.
    pub fn measured(&self) -> (String, String) {
        if !self.binary {
            let [before, area, _] = self.pieces();
            return (before, area);
        }
        let (line, begin, end) = self.byte_cut();
        let piece = |bytes: &[u8]| match std::str::from_utf8(bytes) {
            Ok(s) => s.to_string(),
            Err(_) => bytes.iter().map(|&b| if b.is_ascii() { b as char } else { '\u{fffd}' }).collect(),
        };
        (piece(&line[..begin]), piece(&line[begin..end]))
    }
    /// The line before, in and after the highlighted area; a binary line is cut at bytes.
    pub fn pieces(&self) -> [String; 3] {
        if self.binary {
            let (line, begin, end) = self.byte_cut();
            return [&line[..begin], &line[begin..end], &line[end..]]
                .map(|bytes| crate::source::marked(&crate::source::raw_text(bytes)));
        }
        let (begin, end) = self.highlight();
        let line: Vec<char> = self.source_line.chars().collect();
        [&line[..begin], &line[begin..end], &line[end..]].map(|chars| chars.iter().collect())
    }
    /// The bytes of a binary line and where the highlighted area begins and ends in them.
    fn byte_cut(&self) -> (Vec<u8>, usize, usize) {
        let line = crate::source::printed(&self.source_line);
        let begin = self.column.min(line.len());
        let end = if self.single_line() { self.last_column.clamp(begin, line.len()) } else { line.len() };
        (line, begin, end)
    }
}

/// `off` clamped to the text and moved back to a char boundary, as `Positions::pos` places it: an
/// offset inside a multibyte character counts as that character's start, never a panic.
fn char_floor(text: &str, off: usize) -> usize {
    let mut off = off.min(text.len());
    while !text.is_char_boundary(off) {
        off -= 1;
    }
    off
}

/// 1-based (line, character column) of a byte offset, as RuboCop prints positions.
pub fn line_col(text: &str, off: usize) -> (usize, usize) {
    let off = char_floor(text, off);
    let line_start = text[..off].rfind('\n').map_or(0, |i| i + 1);
    (text[..off].matches('\n').count() + 1, text[line_start..off].chars().count() + 1)
}

/// Offsets where each line of `text` starts, for `line_col_at`.
pub fn line_starts(text: &str) -> Vec<usize> {
    std::iter::once(0).chain(text.match_indices('\n').map(|(i, _)| i + 1)).collect()
}

/// `line_col` with the line starts of `text` indexed once (`line_starts`): no rescan of the text
/// before `off` per lookup.
pub fn line_col_at(text: &str, starts: &[usize], off: usize) -> (usize, usize) {
    let off = char_floor(text, off);
    let line = starts.partition_point(|&s| s <= off);
    (line, text[starts[line - 1]..off].chars().count() + 1)
}

/// Position lookups in one source for `offenses`. Everything here is computed once per source:
/// rescanning the text (or a long line) per offense is quadratic when one long line carries many
/// offenses (`format('%s%s...', ...)` with 100k sequences took 25 s and 4.8 GB).
struct Positions<'a> {
    text: &'a str,
    starts: Vec<usize>,
    /// Binary-encoded sources (magic comment) count columns in bytes, as Ruby does.
    binary: bool,
    /// Characters before every 256th byte.
    chars: Vec<usize>,
    lines: HashMap<usize, Arc<str>>,
    /// A binary source with bytes that are no UTF-8 (`source::lossless`).
    raw_bytes: bool,
    /// How a piece of such a source is shown.
    show: fn(&str) -> String,
}

impl<'a> Positions<'a> {
    fn new(text: &'a str, show: fn(&str) -> String) -> Self {
        let mut starts = vec![0];
        starts.extend(text.match_indices('\n').map(|(i, _)| i + 1));
        let mut chars = vec![0];
        for chunk in text.as_bytes().chunks(256) {
            chars.push(chars.last().unwrap() + char_starts(chunk));
        }
        let binary = crate::source::binary_encoding(text);
        let raw_bytes = binary && crate::source::char_len(true, text) != text.len();
        Positions { text, starts, binary, chars, lines: HashMap::new(), raw_bytes, show }
    }

    /// Columns between two char boundaries.
    fn count(&self, from: usize, to: usize) -> usize {
        let before = |off: usize| self.chars[off / 256] + char_starts(&self.text.as_bytes()[off / 256 * 256..off]);
        if self.raw_bytes {
            let part = self.text.get(from..to);
            return part.map_or(to - from, |s| crate::source::char_len(true, s));
        }
        if self.binary { to - from } else { before(to) - before(from) }
    }

    /// (line, column, line start, offset clamped to a char boundary, but in a binary source, where
    /// a character is a byte). The offset is for `count` only: it may not be one to slice at.
    fn pos(&self, off: usize) -> (usize, usize, usize, usize) {
        // Parser keeps counting columns past the end of the source (Layout/EndOfLine ranges
        // reach beyond the CRLF-normalised text), so an overflow carries into the column.
        let overflow = off.saturating_sub(self.text.len());
        let mut off = off.min(self.text.len());
        while !self.binary && !self.text.is_char_boundary(off) {
            off -= 1;
        }
        let line = self.starts.partition_point(|&s| s <= off);
        let ls = self.starts[line - 1];
        (line, self.count(ls, off) + overflow, ls, off)
    }

    /// RdjsonFormatter#build_suggestions for non-empty `edits` (byte ranges): edits sorted by
    /// start, the source between them copied, each edit's end becoming the next start.
    fn merge(&self, edits: &[(usize, usize, String)]) -> MergedCorrection {
        let begin = edits.iter().map(|e| e.0).min().unwrap_or(0);
        let end = edits.iter().map(|e| e.1).max().unwrap_or(begin);
        let source = |from: usize, to: usize| self.text.get(from.min(self.text.len())..to.min(self.text.len()));
        let mut sorted: Vec<&(usize, usize, String)> = edits.iter().collect();
        sorted.sort_by_key(|e| e.0);
        let mut text = String::new();
        let mut pos = begin;
        for (b, e, replacement) in sorted {
            if pos < *b {
                text.push_str(source(pos, *b).unwrap_or(""));
            }
            text.push_str(replacement);
            pos = *e;
        }
        if pos < end {
            text.push_str(source(pos, end).unwrap_or(""));
        }
        let (line, column, _, _) = self.pos(begin);
        let (last_line, last_column, _, _) = self.pos(end);
        MergedCorrection { line, column, last_line, last_column, text }
    }

    /// The line starting at `ls`, without its newline; shared by every offense on it.
    fn line(&mut self, ls: usize) -> Arc<str> {
        let (text, show) = (self.text, self.raw_bytes.then_some(self.show));
        let line = self.lines.entry(ls).or_insert_with(|| {
            let le = text[ls..].find('\n').map_or(text.len(), |i| ls + i);
            show.map_or_else(|| Arc::from(&text[ls..le]), |show| Arc::from(show(&text[ls..le])))
        });
        line.clone()
    }
}

/// UTF-8 characters starting in `bytes` (bytes that are not continuation bytes).
fn char_starts(bytes: &[u8]) -> usize {
    bytes.iter().filter(|&&b| b & 0xC0 != 0x80).count()
}

/// Turn runner offenses into formatter offenses; `message` annotates each one. A byte that is no
/// UTF-8 is U+FFFD in them.
pub fn offenses(text: &str, list: &[Offense], message: impl Fn(&Offense) -> String) -> Vec<Off> {
    located(text, list, message, crate::source::displayed)
}

/// `offenses` for a `Set`, which prints such a byte as it is: `source::marked` in them.
pub fn printed_offenses(text: &str, list: &[Offense], message: impl Fn(&Offense) -> String) -> Vec<Off> {
    let mut out = located(text, list, message, crate::source::marked);
    for o in out.iter_mut().filter(|o| o.binary) {
        let edits = o.corrections.iter_mut().map(|e| &mut e.replacement);
        let merged = o.merged_correction.iter_mut().map(|m| &mut m.text);
        for s in edits.chain(merged).chain(&mut o.justification) {
            *s = crate::source::marked(s);
        }
    }
    out
}

fn located(text: &str, list: &[Offense], message: impl Fn(&Offense) -> String, show: fn(&str) -> String) -> Vec<Off> {
    let mut main = Positions::new(text, show);
    // Under autocorrect an offense may refer to the source of an earlier iteration.
    let mut earlier: HashMap<*const u8, Positions> = HashMap::new();
    let mut out: Vec<Off> = list
        .iter()
        .map(|o| {
            let p = match &o.source {
                Some(s) => earlier.entry(s.as_ptr()).or_insert_with(|| Positions::new(s, show)),
                None => &mut main,
            };
            let (line, column, ls, start) = p.pos(o.start);
            let (last_line, last_column, _, end) = p.pos(o.end.max(o.start));
            // Range#length is end_pos - begin_pos, past the end of the source included.
            let overflow = o.end.max(o.start).saturating_sub(p.text.len());
            let status = if o.disabled {
                Status::Disabled
            } else if o.corrected && o.todo {
                Status::CorrectedWithTodo
            } else if o.corrected {
                Status::Corrected
            } else if o.correctable {
                Status::Uncorrected
            } else {
                Status::Unsupported
            };
            if o.global {
                // Offense::NO_LOCATION: line 1, column 0, empty source line.
                let (line, column, length, source_line) = (1, 0, 0, Arc::from(""));
                let (last_line, last_column) = (1, 0);
                let (severity, cop, message) = (o.severity, o.cop, message(o));
                return Off {
                    severity,
                    cop,
                    message,
                    status,
                    line,
                    column,
                    last_line,
                    last_column,
                    length,
                    binary: p.binary,
                    source_line,
                    global: true,
                    justification: o.justification.clone(),
                    edits: None,
                    corrections: Vec::new(),
                    merged_correction: None,
                };
            }
            let corrections = o
                .edits
                .iter()
                .flatten()
                .map(|(b, e, replacement)| {
                    let (start_line, column, _, b) = p.pos(*b);
                    let (last_line, last_column, _, e) = p.pos(*e);
                    Edit {
                        start_line,
                        start_column: column + 1,
                        last_line,
                        last_column: if last_column == 0 { 1 } else { last_column },
                        begin_pos: p.count(0, b),
                        end_pos: p.count(0, e),
                        replacement: replacement.clone(),
                    }
                })
                .collect();
            let merged_correction = o.edits.as_deref().filter(|e| !e.is_empty()).map(|e| p.merge(e));
            Off {
                severity: o.severity,
                cop: o.cop,
                message: if p.raw_bytes { show(&message(o)) } else { message(o) },
                status,
                line,
                column,
                last_line,
                last_column,
                length: p.count(start, end) + overflow,
                binary: p.binary,
                source_line: p.line(ls),
                global: false,
                justification: o.justification.clone(),
                edits: o.edits.clone(),
                corrections,
                merged_correction,
            }
        })
        .collect();
    // Offense#<=>: line, column, cop name, message, severity.
    out.sort_by(|a, b| {
        (a.line, a.column, a.cop, &a.message, a.severity).cmp(&(b.line, b.column, b.cop, &b.message, b.severity))
    });
    out
}

/// What MessageAnnotator needs from the command line.
#[derive(Clone, Copy, Default)]
pub struct Annotate {
    pub display_cop_names: Option<bool>,
    /// `--format json` was the last -f (RuboCop compares the raw option string).
    pub json: bool,
    pub extra_details: bool,
    pub display_style_guide: bool,
}

/// MessageAnnotator#annotate.
pub fn annotate(cfg: &Resolved, cop: &str, message: &str, a: Annotate) -> String {
    let all = cfg.all_cops();
    let cop_cfg = cfg.hash.map(cop).cloned().unwrap_or_default();
    let names = match a.display_cop_names {
        Some(v) => v,
        None => !a.json && all.truthy("DisplayCopNames"),
    };
    let mut m = if names { format!("{cop}: {message}") } else { message.to_string() };
    if let Some(d) = cop_cfg.str("Details").filter(|d| !d.is_empty() && (a.extra_details || all.truthy("ExtraDetails")))
    {
        m = format!("{m} {d}");
    }
    if a.display_style_guide || all.truthy("DisplayStyleGuide") {
        let urls = cop_urls(cfg, cop);
        if !urls.is_empty() {
            m = format!("{m} ({})", urls.join(", "));
        }
    }
    m
}

/// MessageAnnotator#urls: the style guide URL, then References / Reference.
pub fn cop_urls(cfg: &Resolved, cop: &str) -> Vec<String> {
    let all = cfg.all_cops();
    let cop_cfg = cfg.hash.map(cop).cloned().unwrap_or_default();
    let mut urls = Vec::new();
    if let Some(url) = cop_cfg.str("StyleGuide").filter(|u| !u.is_empty()) {
        let dept = cop.rsplit_once('/').map_or("", |(d, _)| d);
        let base = cfg
            .hash
            .map(dept)
            .and_then(|d| d.str("StyleGuideBaseURL").map(String::from))
            .or_else(|| all.str("StyleGuideBaseURL").map(String::from));
        let full = match base {
            Some(b) if !b.is_empty() => uri_join(&b, url),
            _ => url.to_string(),
        };
        urls.push(full);
    }
    for key in ["References", "Reference"] {
        match cop_cfg.get(key) {
            Some(crate::config::value::Value::Seq(items)) => {
                urls.extend(items.iter().filter_map(|v| v.as_string()).filter(|s| !s.is_empty()))
            }
            Some(v) => urls.extend(v.as_string().filter(|s| !s.is_empty())),
            None => {}
        }
    }
    urls
}

/// URI.join: RFC 3986 reference resolution (section 5.2), dot segments removed.
fn uri_join(base: &str, url: &str) -> String {
    // A reference with a scheme (`https://z`, `x:y`) stands alone.
    let scheme_end = url.find(':').filter(|&i| {
        i > 0
            && url.as_bytes()[0].is_ascii_alphabetic()
            && url[..i].bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
    });
    if scheme_end.is_some() {
        return url.to_string();
    }
    // base = scheme ":" "//" authority path ["?" query]; its fragment never carries over.
    let base = base.split('#').next().unwrap_or(base);
    let (scheme, rest) = base.split_once("://").map_or(("", base), |(s, r)| (s, r));
    let authority_end = rest.find(['/', '?']).unwrap_or(rest.len());
    let (authority, rest) = rest.split_at(authority_end);
    let (base_path, base_query) = rest.split_once('?').map_or((rest, None), |(p, q)| (p, Some(q)));
    let (reference, fragment) = url.split_once('#').map_or((url, None), |(r, f)| (r, Some(f)));
    let (ref_path, ref_query) = reference.split_once('?').map_or((reference, None), |(p, q)| (p, Some(q)));
    let (authority, path, query) = if let Some(other) = ref_path.strip_prefix("//") {
        let end = other.find('/').unwrap_or(other.len());
        (&other[..end], remove_dot_segments(&other[end..]), ref_query)
    } else if ref_path.is_empty() {
        (authority, base_path.to_string(), ref_query.or(base_query))
    } else if ref_path.starts_with('/') {
        (authority, remove_dot_segments(ref_path), ref_query)
    } else {
        // merge: the base path up to its last `/` (just `/` under an authority with no path).
        let dir = match base_path.rfind('/') {
            Some(i) => &base_path[..=i],
            None if !authority.is_empty() => "/",
            None => "",
        };
        (authority, remove_dot_segments(&format!("{dir}{ref_path}")), ref_query)
    };
    let mut out = if scheme.is_empty() { format!("//{authority}") } else { format!("{scheme}://{authority}") };
    out.push_str(&path);
    if let Some(q) = query {
        out.push('?');
        out.push_str(q);
    }
    if let Some(f) = fragment {
        out.push('#');
        out.push_str(f);
    }
    out
}

/// RFC 3986 5.2.4: `.` and `..` segments resolved (`..` above the root is dropped).
fn remove_dot_segments(path: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    let segments: Vec<&str> = path.split('/').collect();
    for (i, seg) in segments.iter().enumerate() {
        let last = i + 1 == segments.len();
        match *seg {
            "." | ".." => {
                if *seg == ".." && out.len() > 1 {
                    out.pop();
                }
                // A trailing `.`/`..` leaves the path ending in `/`.
                if last {
                    out.push("");
                }
            }
            _ => out.push(seg),
        }
    }
    out.join("/")
}

/// `--fail-level`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailLevel {
    Severity(Severity),
    Autocorrect,
}

/// Severity.minimum_to_fail.
pub fn minimum_to_fail(level: Option<FailLevel>, pwd: &Resolved) -> Severity {
    match level {
        Some(FailLevel::Severity(s)) => s,
        _ => pwd.all_cops().str("FailLevel").and_then(Severity::parse).unwrap_or(Severity::Refactor),
    }
}

/// Command-line state the formatters read.
#[derive(Clone, Default)]
pub struct Opts {
    pub color: Option<bool>,
    pub display_style_guide: bool,
    pub display_only_failed: bool,
    pub fail_level: Option<FailLevel>,
    /// `--only` (with Lint/Syntax added, as RuboCop does).
    pub only: Option<Vec<String>>,
    pub except: Vec<String>,
    /// `@options[:safe_autocorrect]` (-a): the summary points at `rubocop -A`.
    pub safe_autocorrect: bool,
}

/// Shared, read-only context for one run.
pub struct Ctx {
    /// PathUtil.pwd
    pub pwd: String,
    pub opts: Opts,
    /// Rainbow.enabled after --color/--no-color.
    pub global_color: bool,
    pub pwd_config: Arc<Resolved>,
    /// The default configuration (ConfigLoader.default_configuration).
    pub default_config: Arc<Resolved>,
    pub stdout_tty: bool,
    /// Under --no-ruby: the cops not run, and whether Ruby code the config requires (cops of
    /// unknown names) was not run either; `-f json` lists them (docs/json-output.md).
    pub skipped: Option<(Vec<String>, bool)>,
}

impl Ctx {
    /// PathUtil.smart_path
    pub fn smart_path(&self, path: &Path) -> String {
        let p = crate::config::ruby_path(path);
        if p.starts_with(&self.pwd) { self.relative(path) } else { p }
    }

    /// PathUtil.relative_path(path, pwd)
    pub fn relative(&self, path: &Path) -> String {
        let p = crate::config::ruby_path(path);
        if p.starts_with(&self.pwd) {
            p.get(self.pwd.len() + 1..).unwrap_or("").to_string()
        } else {
            relative_path(path, Path::new(&self.pwd))
        }
    }

    /// Cop.support_autocorrect? for the cops rbcop knows.
    pub fn supports_autocorrect(&self, cop: &str) -> bool {
        supports_autocorrect(cop)
    }

    /// Cop#safe_autocorrect? with the default configuration.
    pub fn safe_autocorrect(&self, cop: &str) -> bool {
        let c = self.default_config.hash.map(cop).cloned().unwrap_or_default();
        c.bool("Safe") != Some(false) && c.bool("SafeAutoCorrect") != Some(false)
    }
}

/// Cop.support_autocorrect?: the cop extends AutoCorrector in RuboCop (per src/autocorrect/registry.tsv),
/// whether or not rbcop marks every offense of it correctable (LineLength only sometimes is).
pub fn supports_autocorrect(cop: &str) -> bool {
    crate::autocorrect::registry_supports_autocorrect(cop)
        || crate::plugin::cops().iter().any(|r| r.name == cop && r.cop.correctable())
        || crate::helpers::cop_registry::foreign_autocorrect(cop)
}

/// One inspected file.
pub struct FileOut<'a> {
    pub path: &'a Path,
    pub offenses: Vec<Off>,
    pub config: &'a Resolved,
    /// Formatter#file_problems: the cop errors (and an infinite correction loop) and the cop
    /// warnings the file raised, as printed.
    pub errors: &'a [String],
    pub warnings: &'a [String],
}

pub trait Formatter {
    /// Err carries the message of an exception RuboCop's formatter raises here.
    fn started(&mut self, _out: &mut String, _cx: &Ctx, _targets: &[PathBuf]) -> Result<(), String> {
        Ok(())
    }
    fn file_started(&mut self, _out: &mut String, _cx: &Ctx, _file: &Path) {}
    fn file_finished(&mut self, _out: &mut String, _cx: &Ctx, _file: &FileOut) {}
    fn finished(&mut self, _out: &mut String, _cx: &Ctx, _inspected: &[PathBuf]) {}
    /// Whether the bytes of a binary source that are no UTF-8 are printed as they are. Deliberate
    /// difference: where RuboCop's formatter raises on them, this one prints U+FFFD for each, so that
    /// one such file does not cost the whole report (#1013, docs/known-gaps.md).
    fn prints_raw_bytes(&self) -> bool {
        true
    }
}

/// Rainbow: ANSI colours when enabled.
#[derive(Clone, Copy)]
pub struct Paint(pub bool);

impl Paint {
    /// Rainbow::StringUtils.wrap_with_sgr: the code goes after any SGR codes the string starts
    /// with, and no reset is added to a string that already ends with one.
    pub fn wrap(self, s: &str, code: &str) -> String {
        if !self.0 {
            return s.to_string();
        }
        let mut lead = 0;
        while let Some(rest) = s[lead..].strip_prefix("\x1b[") {
            let digits = rest.bytes().take_while(|b| b.is_ascii_digit() || *b == b';').count();
            if digits == 0 || rest.as_bytes().get(digits) != Some(&b'm') {
                break;
            }
            lead += 2 + digits + 1;
        }
        let reset = if s.ends_with("\x1b[0m") { "" } else { "\x1b[0m" };
        format!("{}\x1b[{code}m{}{reset}", &s[..lead], &s[lead..])
    }
    pub fn red(self, s: &str) -> String {
        self.wrap(s, "31")
    }
    pub fn green(self, s: &str) -> String {
        self.wrap(s, "32")
    }
    pub fn yellow(self, s: &str) -> String {
        self.wrap(s, "33")
    }
    pub fn magenta(self, s: &str) -> String {
        self.wrap(s, "35")
    }
    pub fn cyan(self, s: &str) -> String {
        self.wrap(s, "36")
    }
    /// SimpleTextFormatter::COLOR_FOR_SEVERITY
    pub fn severity(self, s: &str, sev: Severity) -> String {
        self.wrap(s, severity_color(sev))
    }
}

pub fn severity_color(sev: Severity) -> &'static str {
    match sev {
        Severity::Info => "38;5;188",
        Severity::Refactor | Severity::Convention => "33",
        Severity::Warning => "35",
        Severity::Error | Severity::Fatal => "31",
    }
}

/// TextUtil.pluralize
pub fn pluralize(n: usize, thing: &str, no_for_zero: bool) -> String {
    match n {
        0 if no_for_zero => format!("no {thing}s"),
        1 => format!("1 {thing}"),
        _ => format!("{n} {thing}s"),
    }
}

/// String#blank? (RuboCop core ext): empty or only whitespace/NUL.
pub fn blank(s: &str) -> bool {
    s.chars().all(|c| matches!(c, ' ' | '\t' | '\n' | '\x0b' | '\x0c' | '\r' | '\0'))
}

/// `msg.gsub(/`(.*?)`/)` (min = 0) or `/`(.+?)`/` (min = 1); `multiline` is the /m flag.
pub fn sub_backticks(msg: &str, multiline: bool, min: usize, f: impl Fn(&str) -> String) -> String {
    let c: Vec<char> = msg.chars().collect();
    let mut out = String::with_capacity(msg.len());
    let mut i = 0;
    while i < c.len() {
        if c[i] == '`' {
            let first = (i + 1 + min).min(c.len());
            let mut found = None;
            if multiline || !c[i + 1..first].contains(&'\n') {
                for (j, &ch) in c.iter().enumerate().skip(first) {
                    if ch == '`' {
                        found = Some(j);
                        break;
                    }
                    if !multiline && ch == '\n' {
                        break;
                    }
                }
            }
            if let Some(j) = found {
                out.push_str(&f(&c[i + 1..j].iter().collect::<String>()));
                i = j + 1;
                continue;
            }
        }
        out.push(c[i]);
        i += 1;
    }
    out
}

/// Unicode::DisplayWidth.of (the cops' ported table, #628)
pub fn display_width(s: &str) -> usize {
    crate::helpers::alignment::display_width(s)
}

/// Terminal columns of `fd`, if it is a terminal (Unix only; elsewhere None, the default width).
#[cfg(not(unix))]
pub fn winsize(_fd: i32) -> Option<usize> {
    None
}

/// Terminal columns of `fd`, if it is a terminal.
#[cfg(unix)]
pub fn winsize(fd: i32) -> Option<usize> {
    // SAFETY: TIOCGWINSZ fills a winsize struct; we pass a valid pointer to one.
    unsafe {
        let mut ws: libc::winsize = std::mem::zeroed();
        (libc::ioctl(fd, libc::TIOCGWINSZ, &mut ws) == 0).then_some(ws.ws_col as usize)
    }
}

/// FormatterSet::BUILTIN_FORMATTERS_FOR_KEYS
const KEYS: &[&str] = &[
    "[a]utogenconf",
    "[c]lang",
    "[e]macs",
    "[fi]les",
    "[fu]ubar",
    "[g]ithub",
    "[h]tml",
    "[j]son",
    "[ju]nit",
    "[m]arkdown",
    "[o]ffenses",
    "[pa]cman",
    "[p]rogress",
    "[q]uiet",
    "[sa]rif",
    "[s]imple",
    "[t]ap",
    "[w]orst",
];

/// The DisabledConfigFormatter `--auto-gen-config` writes `.rubocop_todo.yml` with.
pub const TODO: &str = "rbcop-todo";

/// `-f rdjson`: Reviewdog Diagnostic Format (formatter/report.rs, Rdjson).
pub const RDJSON: &str = "rdjson";

/// FormatterSet#add_formatter: a `-f` key naming a Ruby class (custom_formatter_class).
pub fn is_class(key: &str) -> bool {
    key.starts_with(|c: char| c.is_ascii_uppercase()) || key.starts_with("::")
}

/// FormatterSet#builtin_formatter_class: the formatter name for a `-f` key.
pub fn resolve(key: &str) -> Result<&'static str, String> {
    // Not a RuboCop formatter: emacs plus each offense's end position, matched by
    // scripts/oracle_formatter.rb, so the parity gate also checks ranges.
    if key == "rbcop-oracle" {
        return Ok("rbcop-oracle");
    }
    // Not a RuboCop formatter either: reviewdog/action-rubocop's RdjsonFormatter, which RuboCop
    // loads with `-r`, so that a reviewdog run need not hand the whole run to RuboCop.
    if key == RDJSON {
        return Ok(RDJSON);
    }
    if is_class(key) {
        return Err(format!("custom formatter classes are not supported by rbcop: {key}"));
    }
    let m: Vec<&str> = KEYS
        .iter()
        .copied()
        .filter(|k| k.starts_with(&format!("[{key}]")) || key == k.replace(['[', ']'], ""))
        .collect();
    match m.as_slice() {
        [] => Err(format!("Formatter \"{key}\" not found.")),
        [one] => Ok(one),
        _ => Err(format!("Cannot determine formatter for \"{key}\"")),
    }
}

fn build(name: &str, color: bool, cx: &Ctx, tty: bool) -> Box<dyn Formatter> {
    use text::{Kind, Text};
    let p = Paint(color);
    match name.replace(['[', ']'], "").as_str() {
        "autogenconf" => Box::new(Text::new(Kind::AutoGenConf, p, tty)),
        "clang" => Box::new(Text::new(Kind::Clang, p, tty)),
        "emacs" => Box::new(report::Emacs),
        "rbcop-oracle" => Box::new(report::Oracle),
        "files" => Box::new(report::Files),
        "fuubar" => Box::new(Text::new(Kind::Fuubar, p, tty)),
        "github" => Box::new(report::Github::default()),
        "html" => Box::new(report::Html::default()),
        "json" => Box::new(report::Json::default()),
        "junit" => Box::new(report::Junit::default()),
        "markdown" => Box::new(report::Markdown::default()),
        "offenses" => Box::new(report::Offenses::new(tty, Paint(cx.global_color))),
        "pacman" => Box::new(Text::new(Kind::Pacman, p, tty)),
        "quiet" => Box::new(Text::new(Kind::Quiet, p, tty)),
        RDJSON => Box::new(report::Rdjson::default()),
        "sarif" => Box::new(report::Sarif::default()),
        "simple" => Box::new(Text::new(Kind::Simple, p, tty)),
        "tap" => Box::new(Text::new(Kind::Tap, p, tty)),
        "worst" => Box::new(report::Worst::default()),
        _ => Box::new(Text::new(Kind::Progress, p, tty)),
    }
}

enum Sink {
    Stdout,
    Stderr,
    File(File, PathBuf),
}

/// FormatterSet: every `-f`/`-o` pair, in command-line order.
pub struct Set {
    items: Vec<(Box<dyn Formatter>, Sink)>,
    /// The first failed write, worded as Ruby's.
    error: Option<String>,
    /// A binary source was reported: the text may have `source::marked` bytes.
    marked: bool,
}

impl Set {
    /// `pairs` are (resolved formatter name, output file); `stderr` is --stderr.
    pub fn new(pairs: &[(&'static str, Option<PathBuf>)], cx: &Ctx, stderr: bool) -> Result<Set, String> {
        let mut items = Vec::new();
        for (name, path) in pairs {
            let (sink, tty) = match path {
                Some(p) => {
                    if let Some(dir) = p.parent().filter(|d| !d.as_os_str().is_empty()) {
                        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
                    }
                    // The todo file stays inside the project and is never written through a symlink.
                    let f = if *name == TODO {
                        crate::autocorrect::write_contained(p, b"", &crate::autogen::gen_context().roots, false)
                            .map_err(|e| format!("{}: {e}", p.display()))?
                    } else {
                        File::create(p).map_err(|e| format!("{}: {e}", p.display()))?
                    };
                    let tty = f.is_terminal();
                    (Sink::File(f, p.clone()), tty)
                }
                None if stderr => (Sink::Stderr, std::io::stderr().is_terminal()),
                None => (Sink::Stdout, cx.stdout_tty),
            };
            // Colorizable#rainbow
            let color = match cx.opts.color {
                Some(c) => c,
                None => tty && cx.global_color,
            };
            // DisabledConfigFormatter (the class `--auto-gen-config` adds), which has no `-f` name.
            let fmt: Box<dyn Formatter> = match path {
                Some(p) if *name == TODO => Box::new(todo::Todo::new(p)),
                _ => build(name, color, cx, tty),
            };
            items.push((fmt, sink));
        }
        Ok(Set { items, error: None, marked: false })
    }

    /// Everything the formatters print goes through here, where `source::marked` bytes become bytes,
    /// or U+FFFD in a format that must be UTF-8.
    fn each(&mut self, mut f: impl FnMut(&mut dyn Formatter, &mut String)) {
        let mut buf = String::new();
        for (fmt, sink) in &mut self.items {
            f(fmt.as_mut(), &mut buf);
            if !buf.is_empty() {
                let bytes: Cow<[u8]> = match self.marked {
                    false => buf.as_bytes().into(),
                    true if fmt.prints_raw_bytes() => crate::source::printed(&buf).into(),
                    true => crate::source::readable(&buf).into_bytes().into(),
                };
                let (written, name) = match sink {
                    Sink::Stdout => (std::io::stdout().write_all(&bytes), "<STDOUT>".to_string()),
                    Sink::Stderr => (std::io::stderr().write_all(&bytes), "<STDERR>".to_string()),
                    Sink::File(file, path) => (file.write_all(&bytes), path.display().to_string()),
                };
                // A closed pipe is ignored (output is going nowhere anyway); any other failure (a full
                // disk, a file size limit) is an error that fails the run, as RuboCop's raise does.
                if let Err(e) = written
                    && e.kind() != std::io::ErrorKind::BrokenPipe
                    && self.error.is_none()
                {
                    let msg = e.to_string();
                    let msg = msg.split(" (os error").next().unwrap_or(&msg).to_string();
                    self.error = Some(format!("{msg} @ rb_sys_fail_on_write - {name}"));
                }
                drop(bytes);
                buf.clear();
            }
        }
    }

    /// Err: a formatter raised (RuboCop then still runs `finished` on every formatter).
    pub fn started(&mut self, cx: &Ctx, targets: &[PathBuf]) -> Result<(), String> {
        let mut err = None;
        self.each(|f, out| {
            if err.is_none() {
                err = f.started(out, cx, targets).err();
            }
        });
        err.map_or(Ok(()), Err)
    }
    pub fn file_started(&mut self, cx: &Ctx, file: &Path) {
        self.each(|f, out| f.file_started(out, cx, file));
    }
    pub fn file_finished(&mut self, cx: &Ctx, file: &FileOut) {
        self.marked |= file.offenses.iter().any(|o| o.binary);
        self.each(|f, out| f.file_finished(out, cx, file));
    }
    /// The first output write that failed since the last call.
    pub fn take_error(&mut self) -> Option<String> {
        self.error.take()
    }
    pub fn finished(&mut self, cx: &Ctx, inspected: &[PathBuf]) {
        self.each(|f, out| f.finished(out, cx, inspected));
        let _ = std::io::stdout().flush();
    }
}

/// Cop::Documentation.url_for with the department's DocumentationBaseURL / DocumentationExtension;
/// None for a plugin cop whose department sets no base URL (only RuboCop's own cops fall back to
/// docs.rubocop.org/rubocop).
pub fn docs_url(config: &crate::config::Resolved, cop: &str) -> Option<String> {
    let dept = cop.rsplit_once('/').map_or("", |(d, _)| d);
    let dept_cfg = config.hash.map(dept).cloned().unwrap_or_default();
    let base = match dept_cfg.str("DocumentationBaseURL") {
        Some(b) => b,
        None if crate::helpers::cop_registry::is_builtin(cop) => "https://docs.rubocop.org/rubocop",
        None => return None,
    };
    let ext = dept_cfg.str("DocumentationExtension").unwrap_or(".html");
    let fragment = cop.to_lowercase().replace('/', "");
    Some(format!("{base}/cops_{}{ext}#{fragment}", dept.to_lowercase().replace('/', "_")))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An offset inside a multibyte character (allowed by `Positions`) counts as that character's
    /// start in every lookup: `-a`'s dedupe and sort used to panic slicing there.
    #[test]
    fn line_col_inside_a_multibyte_character() {
        let text = "x\naé b\n";
        let starts = line_starts(text);
        for off in [3, 4, 5] {
            let want = if off == 5 { (2, 3) } else { (2, 2) };
            assert_eq!(line_col(text, off), want, "{off}");
            assert_eq!(line_col_at(text, &starts, off), want, "{off}");
        }
        assert_eq!(line_col(text, 99), (3, 1));
    }

    #[test]
    fn backticks() {
        let y = |s: &str| format!("<{s}>");
        assert_eq!(sub_backticks("a `b` c `d`", false, 0, y), "a <b> c <d>");
        assert_eq!(sub_backticks("``x`", false, 1, y), "<`x>");
        assert_eq!(sub_backticks("`a\nb` `c`", false, 0, y), "`a\nb< >c`");
        assert_eq!(sub_backticks("`a\nb` `c`", true, 0, y), "<a\nb> <c>");
    }

    #[test]
    fn global_offense_has_no_location() {
        let o = Offense {
            start: 0,
            end: 0,
            cop: "Bundler/GemFilename",
            message: "m".into(),
            severity: Severity::Convention,
            correctable: false,
            global: true,
            corrected: false,
            source: None,
            disabled: false,
            justification: None,
            todo: false,
            edits: None,
        };
        let v = &offenses("source 'x'\n", &[o], |o| o.message.clone())[0];
        assert_eq!((v.line, v.real_column(), v.last_line, v.real_last_column(), v.length), (1, 1, 1, 1, 0));
        assert_eq!(&*v.source_line, "");
        assert_eq!(v.status, Status::Unsupported);
    }

    #[test]
    fn keys() {
        assert_eq!(resolve("p"), Ok("[p]rogress"));
        assert_eq!(resolve("pa"), Ok("[pa]cman"));
        assert_eq!(resolve("fi"), Ok("[fi]les"));
        assert_eq!(resolve("junit"), Ok("[ju]nit"));
        assert!(resolve("f").is_err());
        // rbcop's own formatter takes its full name only.
        assert_eq!(resolve("rdjson"), Ok(RDJSON));
        assert!(resolve("rd").is_err());
    }

    #[test]
    fn style_guide_urls() {
        assert_eq!(uri_join("https://rubystyle.guide", "#x"), "https://rubystyle.guide#x");
        assert_eq!(uri_join("https://a.b/c/d", "e"), "https://a.b/c/e");
        assert_eq!(uri_join("https://a.b/c/d", "https://z"), "https://z");
        // Ruby's URI.join on the same pairs.
        for (base, url, want) in [
            ("https://a.b/c/d", "../x", "https://a.b/x"),
            ("https://a.b/c/d/", "../../x#f", "https://a.b/x#f"),
            ("https://a.b/c/d", "?q=1", "https://a.b/c/d?q=1"),
            ("https://a.b/c/d?p#f", "?q", "https://a.b/c/d?q"),
            ("https://a.b/c/d?p#f", "#g", "https://a.b/c/d?p#g"),
            ("https://a.b", "x", "https://a.b/x"),
            ("https://a.b/c/d", "./x/./y/../z", "https://a.b/c/x/z"),
            ("https://a.b/c/d", "/p/../q", "https://a.b/q"),
            ("https://a.b/c/d", "//other.host/x", "https://other.host/x"),
            ("https://a.b/c/d", "", "https://a.b/c/d"),
            ("https://a.b/c/d", "../../../../x", "https://a.b/x"),
            ("https://a.b/c/d", "x:y", "x:y"),
        ] {
            assert_eq!(uri_join(base, url), want, "{base} + {url}");
        }
    }
}
