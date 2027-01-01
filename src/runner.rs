//! Run the enabled cops over one file: parse once, walk once, dispatch nodes by kind.

use crate::autocorrect::{self, Mode, corrector::Corrector};
use crate::config::{CopConfig, Resolved, target_ruby, value::Value};
use crate::cop::{Cop, Cx, Facts, Fixes, Heredoc, Offense, Severity};
use crate::directives;
use crate::helpers::comment_config::{StatementBounds, code_lines};
use crate::node_kind;
use crate::source::{Comment, Source};
use ruby_prism::{
    ArgumentsNode, BlockArgumentNode, BlockNode, BlockParameterNode, CallNode, ConstantPathNode, ElseNode, EnsureNode,
    InterpolatedStringNode, LocalVariableTargetNode, Node, ParametersNode, RegularExpressionNode, RescueNode,
    SplatNode, StatementsNode, StringNode, Visit, XStringNode,
};
use std::path::Path;
use std::sync::Arc;

/// A file's bytes as read and as its corrections would leave them.
pub type BeforeAfter = (Arc<[u8]>, Arc<[u8]>);

/// What happened to one file.
pub struct FileReport {
    pub offenses: Vec<Offense>,
    /// Source text (after CRLF normalisation), kept for formatters that print code.
    pub text: String,
    /// Warnings printed when the file is reported (`no department given` for directive names).
    pub warnings: Vec<String>,
    /// The error that ends the run at this file, before it is reported (see `poison_raise`).
    pub abort: Option<String>,
    /// Under autocorrect, the (before, after) sources Runner#record_diff diffs for `--diff`: one
    /// per correcting inspection loop.
    pub diffs: Vec<BeforeAfter>,
}

impl FileReport {
    /// The source an offense's offsets refer to (autocorrect keeps each iteration's source).
    pub fn text_of<'a>(&'a self, o: &'a Offense) -> &'a str {
        o.source.as_deref().unwrap_or(&self.text)
    }
}

struct Active<'c> {
    name: &'static str,
    cop: &'static dyn Cop,
    cfg: &'c CopConfig,
}

/// Inspect one file. `selected` filters cop names (from --only / --except).
pub fn inspect(
    path: &Path,
    display: &str,
    text: String,
    cfg: &Resolved,
    selected: &dyn Fn(&str) -> bool,
) -> FileReport {
    // parser's Source::Buffer normalises CRLF before any cop sees the source; the raw text stays
    // available (ProcessedSource#raw_source) for cops such as Layout/EndOfLine.
    let (text, raw) = if text.contains("\r\n") { (text.replace("\r\n", "\n"), Some(text)) } else { (text, None) };
    let shared: Arc<str> = Arc::from(text.as_str());
    directives::take_warnings();
    take_abort();
    let (mut offenses, _, disabled) =
        analyze(path, display, &shared, raw.as_deref(), cfg, selected, None, Redundant::Own);
    if display_suppressed() {
        offenses.extend(disabled);
    }
    FileReport { offenses, text, warnings: directives::take_warnings(), abort: take_abort(), diffs: Vec::new() }
}

/// Inspect a file's bytes as read, transcoded from the encoding its magic comment names
/// (`source::reencode`; a transcoding error is all RuboCop reports). A source that must be UTF-8
/// (`source::must_be_utf8`) but is not gets only RuboCop's Lint/Syntax `Invalid byte sequence in
/// utf-8.`; other non-UTF-8 sources (encodings without a table) are inspected lossily.
pub fn inspect_bytes(
    path: &Path,
    display: &str,
    bytes: Vec<u8>,
    cfg: &Resolved,
    selected: &dyn Fn(&str) -> bool,
) -> FileReport {
    // Team#roundup_relevant_cops drops an excluded Lint/Syntax too: a project config cannot
    // exclude it, but a plugin's default.yml can (rubocop-erb's `**/*.erb`).
    let selected = &|cop: &str| selected(cop) && (cop != "Lint/Syntax" || cfg.relevant(cfg.cop(cop), path));
    let bytes = match crate::source::reencode(bytes) {
        crate::source::Reencoded::AsIs(b) => b,
        crate::source::Reencoded::Text(text) => text.into_bytes(),
        crate::source::Reencoded::Error(b, msg) => {
            let offenses = encoding_error_offense(path, cfg, msg, selected).into_iter().collect();
            let text = String::from_utf8_lossy(&b).into_owned();
            return FileReport { offenses, text, warnings: Vec::new(), abort: None, diffs: Vec::new() };
        }
    };
    match crate::source::lossless(bytes) {
        Ok(text) => inspect(path, display, text, cfg, selected),
        Err(bytes) => {
            let text = crate::source::lossy(&bytes);
            if !crate::source::must_be_utf8(&text) {
                return inspect(path, display, text, cfg, selected);
            }
            let offenses = encoding_error_offense(path, cfg, "Invalid byte sequence in utf-8.".into(), selected)
                .into_iter()
                .collect();
            FileReport { offenses, text, warnings: Vec::new(), abort: None, diffs: Vec::new() }
        }
    }
}

/// AutocorrectLogic#multiline_ranges: heredocs (to their terminator), backslash-continued strings
/// (whole lines), percent arrays and multi-line dstrs, in AST pre-order.
fn literal_ranges(src: &Source, program: &Node) -> Vec<(usize, usize)> {
    use ruby_prism::Visit;
    struct V<'a> {
        src: &'a Source<'a>,
        out: Vec<(usize, usize)>,
    }
    impl V<'_> {
        fn string(
            &mut self,
            node: &Node,
            opening: Option<ruby_prism::Location>,
            closing: Option<ruby_prism::Location>,
        ) {
            let l = node.location();
            let (s, e) = (l.start_offset(), l.end_offset());
            if let (Some(o), Some(c)) = (&opening, &closing)
                && o.as_slice().starts_with(b"<<")
            {
                // `source_range.join(loc.heredoc_end)`: the terminator without its newline.
                let end = c.end_offset() - usize::from(c.as_slice().ends_with(b"\n"));
                self.out.push((o.start_offset(), end));
                return;
            }
            let text = &self.src.text[s..e];
            // /\\\s*$/: a backslash with only whitespace after it on its line.
            let continued = text.match_indices('\\').any(|(i, _)| {
                text[i + 1..]
                    .split('\n')
                    .next()
                    .unwrap_or("")
                    .bytes()
                    .all(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\x0b' | b'\x0c'))
            });
            if continued {
                let first = self.src.line_start(self.src.line_of(s));
                let last = self.src.line_of(e);
                self.out.push((first, self.src.line_start(last) + self.src.lines.get(last - 1).map_or(0, |l| l.len())));
                return;
            }
            let dstr = node.as_interpolated_string_node().is_some() || crate::ast::is_parser_dstr(node);
            if dstr && self.src.line_of(s) != self.src.line_of(e) {
                self.out.push((s, e));
            }
        }
    }
    impl<'pr> Visit<'pr> for V<'_> {
        fn visit_branch_node_enter(&mut self, node: Node<'pr>) {
            match &node {
                Node::InterpolatedStringNode { .. } => {
                    let n = node.as_interpolated_string_node().unwrap();
                    self.string(&node, n.opening_loc(), n.closing_loc());
                }
                Node::InterpolatedXStringNode { .. } => {
                    let n = node.as_interpolated_x_string_node().unwrap();
                    self.string(&node, Some(n.opening_loc()), Some(n.closing_loc()));
                }
                Node::ArrayNode { .. } => {
                    let n = node.as_array_node().unwrap();
                    if n.opening_loc().is_some_and(|o| o.as_slice().starts_with(b"%")) {
                        let l = node.location();
                        self.out.push((l.start_offset(), l.end_offset()));
                    }
                }
                _ => {}
            }
        }
        fn visit_leaf_node_enter(&mut self, node: Node<'pr>) {
            match &node {
                Node::StringNode { .. } => {
                    let n = node.as_string_node().unwrap();
                    self.string(&node, n.opening_loc(), n.closing_loc());
                }
                Node::XStringNode { .. } => {
                    let n = node.as_x_string_node().unwrap();
                    self.string(&node, Some(n.opening_loc()), Some(n.closing_loc()));
                }
                _ => {}
            }
        }
    }
    let mut v = V { src, out: Vec::new() };
    v.visit(program);
    v.out
}

thread_local! {
    /// Under `--lsp`: the multiline literal ranges of the file last inspected with a tree.
    static LITERALS: std::cell::RefCell<Option<Vec<(usize, usize)>>> = const { std::cell::RefCell::new(None) };
}

/// LSP::DisableCommentEdits#multiline_ranges of the file inspected since the last call (`--lsp`),
/// None when it did not parse (no `processed_source.ast`).
pub fn take_literal_ranges() -> Option<Vec<(usize, usize)>> {
    LITERALS.with(|l| l.borrow_mut().take())
}

/// Lint/Syntax#add_offense_from_error for a source Parser::Source::Buffer#source= rejected: a
/// global offense, beautified message, no version note.
pub fn encoding_error_offense(
    path: &Path,
    cfg: &Resolved,
    message: String,
    selected: &dyn Fn(&str) -> bool,
) -> Option<Offense> {
    // Lint/Syntax is not mobilized under -x, --only-guide-cops or `StyleGuideCopsOnly`, nor where
    // it is excluded (see inspect_bytes).
    if !selected("Lint/Syntax") || !cfg.relevant(cfg.cop("Lint/Syntax"), path) {
        return None;
    }
    Some(Offense {
        start: 0,
        end: 0,
        cop: "Lint/Syntax",
        message,
        severity: Severity::Fatal,
        correctable: false,
        global: true,
        corrected: false,
        source: None,
        disabled: false,
        justification: None,
        todo: false,
        edits: None,
    })
}

/// How Ruby words a failed `File.read`/`File.open` of `path` (RuboCop raises its own error for a
/// missing file).
pub fn io_error(e: &std::io::Error, path: &Path) -> String {
    if e.kind() == std::io::ErrorKind::NotFound {
        return format!("Error: No such file or directory: {}", crate::config::ruby_path(path));
    }
    let msg = e.to_string();
    let msg = msg.split(" (os error").next().unwrap_or(&msg);
    format!("{msg} @ rb_sysopen - {}", crate::config::ruby_path(path))
}

/// One autocorrect iteration (see `crate::autocorrect::correct`): the offenses and, unless nothing
/// was corrected, the collated corrector. Like Team#investigate_with_corrector, offenses of cops
/// that do not autocorrect are only reported when no correction was made. Also returns the
/// offenses disabled by comments (status :disabled), which RuboCop keeps for
/// Lint/RedundantCopDisableDirective and `--display-suppressed`.
pub fn analyze_for_correction(
    path: &Path,
    display: &str,
    text: &Arc<str>,
    raw_text: Option<&str>,
    cfg: &Resolved,
    selected: &dyn Fn(&str) -> bool,
    mode: Mode,
) -> (Vec<Offense>, Option<Corrector>, Vec<Offense>) {
    analyze(path, display, text, raw_text, cfg, selected, Some(mode), Redundant::Skip)
}

/// Runner#add_redundant_disables after an autocorrect loop: Lint/RedundantCopDisableDirective
/// alone, judging the directives of `text` against `checked` (every offense the loop found).
pub fn redundant_disables(
    path: &Path,
    display: &str,
    text: &Arc<str>,
    cfg: &Resolved,
    selected: &dyn Fn(&str) -> bool,
    mode: Mode,
    checked: &[Span],
) -> (Vec<Offense>, Option<Corrector>) {
    let (mut offenses, corrector, disabled) =
        analyze(path, display, text, None, cfg, selected, Some(mode), Redundant::Only(checked));
    if display_suppressed() {
        offenses.extend(disabled);
    }
    (offenses, corrector)
}

/// An offense as Lint/RedundantCopDisableDirective sees it: cop, first line, last line.
pub type Span = (&'static str, usize, usize);

/// When Lint/RedundantCopDisableDirective runs (it needs every other cop's offenses).
#[derive(Clone, Copy)]
enum Redundant<'a> {
    /// After this file's cops (plain inspection).
    Own,
    /// Not in this pass (autocorrect iterations).
    Skip,
    /// Only it, against offenses found earlier.
    Only(&'a [Span]),
}

const REDUNDANT_DISABLE: &str = "Lint/RedundantCopDisableDirective";

/// Bytes a rewritten copy changed: (offset, new byte).
pub type ByteEdits = Vec<(usize, u8)>;

/// The parse of `text` that cops see and syntax checks judge, with the lexer's tokens (below 3.3),
/// the offsets of the comment lines the parse added (to drop from the file's comments), and the
/// bytes the parsed copy changed besides those (`Source::lex_tokens` lexes the same copy).
/// `analyze` and the reparse checks (`reparsed_equivalence`) share it; `buf` holds a rewritten copy.
pub fn parse_for_target<'t>(
    text: &'t str,
    buf: &'t mut Vec<u8>,
    version: &'static str,
    target_ruby: f64,
) -> (ruby_prism::ParseResult<'t>, Vec<ruby_prism::Token>, Vec<usize>, ByteEdits, crate::legacy_syntax::Found) {
    let utf8 = !crate::source::binary_encoding(text);
    // Below 3.3 RuboCop parses with the parser gem, which accepts some things Prism rejects.
    if target_ruby >= 3.3 {
        return (
            ruby_prism::parse_with_version(text.as_bytes(), version, utf8),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
        );
    }
    let (mut result, mut tokens) = ruby_prism::parse_with_version_and_tokens(text.as_bytes(), version, utf8, true);
    let mut errors = result.errors().next().is_some();
    let mut pattern_errors = crate::legacy_syntax::pattern_errors(&result);
    // Up to 2.5 an `else` without `rescue` in a body is the parser gem's warning: the copy has it
    // blanked out (a `;` where nothing separates it from the statement before), so Prism parses
    // the body around it as the parser gem does instead of recovering from its error (#625).
    let lonely: Vec<(usize, &[u8])> = if target_ruby < 2.6 {
        useless_elses(&tokens, errors, target_ruby)
            .into_iter()
            .map(|o| {
                let before = text[..o].trim_end_matches([' ', '\t']);
                (o, if before.is_empty() || before.ends_with(['\n', ';']) { &b"    "[..] } else { &b";   "[..] })
            })
            .collect()
    } else {
        Vec::new()
    };
    // Rewrites of a copy for Prism, keeping every offset (and valid UTF-8); the original bytes are
    // written back once parsed, so node text is the user's text (#169).
    let mut copy: Option<Vec<u8>> = None;
    let mut edits: Vec<(usize, u8)> = Vec::new();
    // What the parser gem's lexer reports and reads on after.
    let mut lexer_errors = Vec::new();
    let mut stand_ins: Vec<(char, Option<char>)> = Vec::new();
    let mut present: Option<std::collections::HashSet<char>> = None;
    // Heredoc terminators the copy has Prism find past their indentation: (found, line start).
    let mut heredoc_ends: Vec<(usize, usize)> = Vec::new();
    // Each rewrite is found in the tokens of the copy so far, which one rewrite can change for
    // another (a heredoc a NUL closes ends before an indented `__END__` or a constant, #306): parse
    // the copy again until no rewrite is left.
    // ponytail: bounded at 8 rounds; each round removes what it rewrites, so real files need 1-2.
    for _ in 0..8 {
        let cur = copy.as_deref().map_or(text, |c| std::str::from_utf8(c).unwrap_or(text));
        let mut round: Vec<(usize, u8)> = Vec::new();
        for &(o, blank) in &lonely {
            round.extend((o..).zip(blank.iter().copied()));
        }
        // The parser gem's lexer starts a constant only at ASCII `A`-`Z` (`Ж = 1` is a local): such
        // a CONSTANT's first character becomes, for Prism, a lowercase stand-in the file does not use
        // (#219, #259); each capital keeps its own (or none, when every candidate is in the file).
        // So does a label's (`def a(Ж: 1)`), whose keyword parameter those constants read.
        let capital = |t: &&ruby_prism::Token| match t.kind {
            "CONSTANT" => true,
            "LABEL" => cur[t.start..].starts_with(char::is_uppercase),
            _ => false,
        };
        for t in tokens.iter().filter(capital) {
            let Some(c) = crate::legacy_syntax::non_ascii_constant_start(&cur[t.start..]) else { continue };
            let l = match stand_ins.iter().find(|&&(k, _)| k == c) {
                Some(&(_, l)) => l,
                None => {
                    let present = present.get_or_insert_with(|| text.chars().collect());
                    let l = crate::legacy_syntax::stand_in(c, present, &stand_ins);
                    stand_ins.push((c, l));
                    l
                }
            };
            let Some(l) = l else { continue };
            let mut enc = [0u8; 4];
            round.extend((t.start..).zip(l.encode_utf8(&mut enc).bytes()));
        }
        // An indented `__END__` ends the input for the parser gem (#228), also before a NUL, ^D or ^Z
        // (#505): the copy has it start its line (`__END__\n` + the indentation, same length, cut at
        // the end of the file).
        if cur.contains("__END__")
            && let Some((line, indent)) = crate::legacy_syntax::indented_data_marker(cur, &tokens)
        {
            round.extend((line..cur.len()).zip(b"__END__\n".iter().copied().chain(std::iter::repeat_n(b' ', indent))));
        }
        // Embedded documents the parser gem's lexer starts or ends where Prism does not (after a
        // BOM, #512; indented; `=beginx`, `=endx`).
        if cur.contains("=begin") {
            round.extend(crate::legacy_syntax::embdoc_fixups(cur, text, &tokens));
        }
        // A column-0 `__END__` the parser gem reads as an identifier (after `=`, `(`, `,`, `.`, a
        // `\` continuation, ...) is an identifier the file does not use, so Prism lexes on (#337).
        if cur.contains("__END__")
            && let Some(at) = crate::legacy_syntax::identifier_data_marker(cur, &tokens)
            && let Some(name) = crate::legacy_syntax::end_stand_in(text)
        {
            round.extend((at..).zip(name.bytes()));
        }
        // `def self&.foo` is a singleton method for the parser gem: the copy has `def self .foo` (#492).
        if errors {
            round.extend(crate::legacy_syntax::defs_and_dots(cur, &tokens, target_ruby).into_iter().map(|o| (o, b' ')));
            round.extend(crate::legacy_syntax::ampersand_calls(&tokens).into_iter().map(|o| (o, b'|')));
            round.extend(crate::legacy_syntax::pattern_edits(cur, &pattern_errors));
            let (bytes, found) = crate::legacy_syntax::lexer_edits(cur, &tokens, &pattern_errors);
            round.extend(bytes);
            lexer_errors.extend(found);
        }
        if cur.contains(['\x0b', '\x0c', '\r']) {
            round.extend(crate::legacy_syntax::heredoc_end_indents(cur, &tokens));
        }
        if cur.contains("\\\r\n") {
            let (bytes, found) = crate::legacy_syntax::backslash_before_cr(cur, &tokens);
            round.extend(bytes);
            lexer_errors.extend(found);
        }
        // A NUL, ^D or ^Z ends a heredoc line for the parser gem's lexer: those that make a
        // terminator line become newlines (#247, #543), also where a later terminator closes the
        // heredoc for Prism (#544).
        if cur.contains(['\0', '\x04', '\x1a']) {
            let breaks = crate::legacy_syntax::heredoc_nul_breaks(cur, &tokens, !errors);
            round.extend(breaks.into_iter().map(|o| (o, b'\n')));
        }
        // The parser gem ends a plain heredoc at its delimiter after spaces and tabs (a `<<''` at a
        // blank line), Prism only at the delimiter alone (#318, #355): see plain_heredoc_terminator.
        // A heredoc after another on its line starts where the parser gem ends that one: Prism's
        // tokens do not show it when Prism's body runs on (#357), so each body is scanned once.
        let mut chain: Option<(usize, usize)> = None;
        for (i, t) in tokens.iter().enumerate().filter(|(_, t)| t.kind == "HEREDOC_START") {
            let line_end = cur[t.end..].find('\n').map_or(cur.len(), |n| t.end + n);
            let body = chain.filter(|c| c.0 == line_end).map(|c| c.1);
            chain = None;
            if let Some(h) = crate::legacy_syntax::plain_heredoc_terminator(cur, &tokens, i, body) {
                chain = Some((line_end, h.after));
                round.extend(h.edits);
                heredoc_ends.extend(h.moved);
            }
        }
        round.retain(|&(o, b)| cur.as_bytes()[o] != b);
        if round.is_empty() {
            break;
        }
        let bytes = copy.get_or_insert_with(|| text.as_bytes().to_vec());
        for &(o, b) in &round {
            bytes[o] = b;
        }
        edits.extend(round);
        let (r, t) = ruby_prism::parse_with_version_and_tokens(bytes, version, utf8, true);
        (errors, tokens) = (r.errors().next().is_some(), t);
        pattern_errors = crate::legacy_syntax::pattern_errors(&r);
    }
    let mut restore: Vec<(usize, u8)> = edits.iter().map(|&(o, _)| (o, text.as_bytes()[o])).collect();
    let mut fake = Vec::new();
    // 2.7 to 3.2: the parser gem continues a call over whitespace-only lines before a leading
    // `.`/`&.`, where Prism ends the expression. Parse with those lines made comment lines instead.
    if target_ruby >= 2.7 && errors {
        let dots: Vec<usize> =
            tokens.iter().filter(|t| matches!(t.kind, "DOT" | "AMPERSAND_DOT")).map(|t| t.start).collect();
        let current = copy.as_deref().map_or(text, |c| std::str::from_utf8(c).unwrap_or(text));
        if let Some((rewritten, added)) = crate::legacy_syntax::continue_over_blank_lines(current, &dots) {
            restore.extend(added.iter().map(|&f| (f, text.as_bytes()[f])));
            copy = Some(rewritten);
            fake = added;
        }
    }
    if let Some(c) = copy {
        *buf = c;
        (result, tokens) = ruby_prism::parse_with_version_and_tokens_restoring(buf, version, utf8, true, &restore);
        if !heredoc_ends.is_empty() {
            heredoc_ends.sort_unstable();
            result.move_heredoc_ends(&heredoc_ends);
            for t in tokens.iter_mut().filter(|t| matches!(t.kind, "HEREDOC_END" | "STRING_CONTENT")) {
                for o in [&mut t.start, &mut t.end] {
                    if let Ok(i) = heredoc_ends.binary_search_by_key(&*o, |e| e.0) {
                        *o = heredoc_ends[i].1;
                    }
                }
            }
        }
    }
    // A delimiter Prism lexes byte-wise (`%<U+00A0>q(`) splits a character between two tokens:
    // move the split to the character's end so every token slices the text (#250).
    let ceil = |mut o: usize| {
        while !text.is_char_boundary(o) {
            o += 1;
        }
        o
    };
    for t in &mut tokens {
        (t.start, t.end) = (ceil(t.start), ceil(t.end));
    }
    // Numbered parameters are 2.7+: below that `foo { _1 }` is a block without arguments.
    if target_ruby < 2.7 {
        result.drop_numbered_parameters(None);
    }
    // Below 3.0 `_1 = 1` declares a local whose reads Prism gives as calls (#364), or (2.7+, in a
    // block) as numbered parameters. From 3.0 only a named capture or some pattern variables do
    // (#533), and Prism's reserved-name errors there go.
    if text.as_bytes().windows(2).any(|w| w[0] == b'_' && matches!(w[1], b'1'..=b'9')) {
        let accept = (target_ruby >= 3.0).then(|| crate::syntax::accepted_numbered_targets(&result.node()));
        if let Some(a) = accept.as_ref().filter(|a| !a.is_empty()) {
            result.drop_errors("parameter_numbered_reserved", a);
        }
        if accept.as_ref().is_none_or(|a| !a.is_empty()) {
            let (reads, blocks, numblocks) = crate::syntax::assigned_numbered_reads(&result.node(), accept);
            if !reads.is_empty() {
                result.variable_calls_as_locals(&reads);
            }
            if target_ruby >= 2.7 && !blocks.is_empty() {
                result.drop_numbered_parameters(Some(&blocks));
                result.add_numbered_parameters(&numblocks);
            }
        }
    }
    (result, tokens, fake, edits, lexer_errors)
}

/// rubocop-rails MigrationFileSkippable (prepended to every cop's add_offense once the gem loads):
/// a file whose name holds a 14-digit timestamp at or before `AllCops: MigratedSchemaVersion` gets
/// no offenses (and so no corrections) from any cop.
fn already_migrated_file(path: &Path, cfg: &Resolved) -> bool {
    use crate::config::value::Value;
    let version = match cfg.all_cops().get("MigratedSchemaVersion") {
        None | Some(Value::Null) => return false,
        Some(Value::Str(s)) => s.clone(),
        Some(Value::Int(i)) => i.to_string(),
        Some(v) => v.as_string().unwrap_or_default(),
    };
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let bytes = name.as_bytes();
    let stamp = (0..bytes.len().saturating_sub(13)).find(|&i| bytes[i..i + 14].iter().all(u8::is_ascii_digit));
    // `schema_version <= migrated_schema_version.to_s`: a String comparison.
    stamp.is_some_and(|i| name[i..i + 14] <= *version)
}

#[allow(clippy::too_many_arguments)]
fn analyze(
    path: &Path,
    display: &str,
    shared: &Arc<str>,
    raw_text: Option<&str>,
    cfg: &Resolved,
    selected: &dyn Fn(&str) -> bool,
    mode: Option<Mode>,
    redundant: Redundant,
) -> (Vec<Offense>, Option<Corrector>, Vec<Offense>) {
    let rails = crate::helpers::cop_registry::plugin_loaded("rubocop-rails");
    if rails && already_migrated_file(path, cfg) {
        // MigrationFileSkippable skips only add_offense: the cops still run, so their errors and
        // the directive warnings stay, and nothing is offended or corrected (no mode).
        SKIP_OFFENSES.with(|s| s.set(true));
        investigate(path, display, shared, raw_text, cfg, selected, None, redundant, rails);
        SKIP_OFFENSES.with(|s| s.set(false));
        return (Vec::new(), None, Vec::new());
    }
    investigate(path, display, shared, raw_text, cfg, selected, mode, redundant, rails)
}

#[allow(clippy::too_many_arguments)]
fn investigate(
    path: &Path,
    display: &str,
    shared: &Arc<str>,
    raw_text: Option<&str>,
    cfg: &Resolved,
    selected: &dyn Fn(&str) -> bool,
    mode: Option<Mode>,
    redundant: Redundant,
    rails: bool,
) -> (Vec<Offense>, Option<Corrector>, Vec<Offense>) {
    let text: &str = shared;
    let raw_text = raw_text.unwrap_or(text);
    let warned_before = directives::warnings_len();
    COMMENTS_READ.with(|r| r.set(false));
    let version = target_ruby::prism_version(cfg.target_ruby);
    // Below 3.3 RuboCop parses with the parser gem, which accepts some things Prism rejects.
    let parser_gem = cfg.target_ruby < 3.3;
    crate::helpers::literal_node::set_fold_sign(parser_gem);
    let mut buf = Vec::new();
    // From 3.3 the parse is parse_for_target's plain one, with the lexer's tokens collected on the
    // way when a cop will read them: `Source::lex_tokens` would otherwise parse the same text again
    // for them (#780). Collecting costs about 5% of a run whose cops read no tokens (`--only`).
    // ponytail: default-on cops that read every file's tokens; any other token reader lexes lazily.
    let lexed = !parser_gem
        && ["Layout/ExtraSpacing", "Layout/LeadingEmptyLines", "Naming/AsciiIdentifiers"]
            .iter()
            .any(|&c| selected(c) && cfg.cop_enabled(c));
    let (result, tokens, fake, edits, lexer_errors) = if !lexed {
        parse_for_target(text, &mut buf, version, cfg.target_ruby)
    } else {
        let utf8 = !crate::source::binary_encoding(text);
        let (r, t) = ruby_prism::parse_with_version_and_tokens(text.as_bytes(), version, utf8, false);
        (r, t, Vec::new(), Vec::new(), Vec::new())
    };
    let accepted_offsets = if parser_gem { crate::syntax::accepted_offsets(&result) } else { Vec::new() };
    // The depth guard is asked up to four times below; the tree is walked for it once (#388), in
    // the same walk as the error checks that need a tree (#780): None when too deep.
    let checks = std::cell::OnceCell::new();
    let checks = || checks.get_or_init(|| crate::syntax::pre_cop_checks(&result.node(), (!parser_gem).then_some(text)));
    let too_deep = || checks().is_none();
    let mut errors: Vec<(usize, usize, String)> = result
        .errors()
        .filter(|e| !tolerated(e, parser_gem, cfg.target_ruby, text, &accepted_offsets))
        .map(|e| {
            let loc = e.location();
            let message = String::from_utf8_lossy(e.message());
            crate::syntax::translate(e.type_name(), &message, loc.start_offset(), loc.end_offset(), text)
        })
        .collect();
    // ...rejects syntax newer than the target, and reports where its grammar fails rather than
    // Prism's messages (semantic errors keep their translated parser-gem messages).
    if parser_gem {
        // The parser-gem simulation below walks the tree recursively (`legacy_syntax::diagnostics`),
        // so the depth guard (see `program` below) comes first here: a long chain overflowed (#351).
        if too_deep() {
            file_error(format!("rbcop: {display}: nested more than {MAX_AST_DEPTH} levels deep, not inspected."));
            return (Vec::new(), None, Vec::new());
        }
        errors = parser_gem_errors(&result, &tokens, text, cfg.target_ruby, &accepted_offsets, lexer_errors);
        // The gem's builder gives an empty lonely `else` a nil child, which RuboCop's AST cannot hold.
        if errors.is_empty() && crate::legacy_syntax::empty_lonely_else(text, &tokens, &edits) {
            ABORT.with(|a| *a.borrow_mut() = Some("undefined method 'type' for nil".to_string()));
            return (Vec::new(), None, Vec::new());
        }
    }
    // Pattern variable names and singleton methods on a hash the parser gem's builder rejects, only
    // reached when Prism found no error (a tree walk, so only on trees the depth check below accepts).
    if parser_gem
        && errors.is_empty()
        && let Some((patterns, _)) = checks()
    {
        errors.extend(patterns.iter().cloned());
    }
    // Onigmo compile errors of static regexps (below 3.3 they are semantic errors above), reported
    // by the Prism translation only when the file otherwise parses.
    if !parser_gem
        && errors.is_empty()
        && let Some((_, regexps)) = checks()
    {
        errors.extend(regexps.iter().cloned());
    }
    let comments: Vec<Comment> = result
        .comments()
        .filter(|c| !fake.contains(&c.location().start_offset()))
        .map(|c| {
            let (start, mut end) = (c.location().start_offset(), c.location().end_offset());
            let mut embdoc = c.type_() == ruby_prism::CommentType::EmbDocComment;
            // A one-line embedded document the copy has as a `#` comment (`=begin=end`, #534),
            // its newline included as in any embedded document.
            if !embdoc && parser_gem && text[start..].starts_with("=begin") {
                embdoc = true;
                end += usize::from(text.as_bytes().get(end) == Some(&b'\n'));
            }
            Comment { start, end, embdoc }
        })
        .collect();
    let data = result.data_loc().map(|d| d.start_offset());
    let mut src = Source::new(display, text, comments, data, version);
    src.raw_text = raw_text;
    src.parser_gem = parser_gem;
    src.target_ruby = cfg.target_ruby;
    src.lex_edits = edits;
    if cfg.target_ruby < 2.7 {
        src.numbered_sends = crate::syntax::legacy_numbered_sends(&result.node());
    }
    if parser_gem {
        src.gem_silent_comments = crate::legacy_syntax::comments_without_newline(&tokens, text, cfg.target_ruby);
    }
    if parser_gem && text.contains("\\\n") {
        src.gem_newlines = crate::legacy_syntax::newline_offsets(&tokens, text, cfg.target_ruby);
    }
    // From 3.3 the runner's parse is parse_warnings::parse (unedited text, same version and
    // encoding): its warnings save that second parse.
    if !parser_gem {
        let _ = src.parse_warnings.set(crate::helpers::parse_warnings::from_result(&result));
    }
    if lexed {
        src.set_lex_tokens(&tokens);
    }

    // CommentConfig is analyzed once per investigation, not again for the redundant-directive pass
    // (it reuses the processed source).
    let warn = !matches!(redundant, Redundant::Only(_));
    if !errors.is_empty() {
        return (lint_syntax_offenses(errors, &src, warn, selected, cfg, path, mode), None, Vec::new());
    }

    // Team#roundup_relevant_cops asks CommentConfig#opt_in_cops before any cop runs; its `no
    // department given` warnings print then.
    let (opted_in, opt_in_warnings) = directives::opted_in(&src);
    if warn {
        FILE_ERRORS.with(|e| e.borrow_mut().extend(opt_in_warnings.into_iter().map(|w| (None, w, true))));
    }
    // What the investigation's cop errors and CommentConfig warnings come after.
    let errors_before = file_errors_len();
    let only_redundant = matches!(redundant, Redundant::Only(_));
    // Every file asks this of every cop: each cop's plugin is looked up once per run (#388).
    static PLUGINS: std::sync::LazyLock<Vec<Option<&'static crate::helpers::cop_registry::NativePlugin>>> =
        std::sync::LazyLock::new(|| {
            crate::plugin::cops().iter().map(|r| crate::helpers::cop_registry::plugin_of(r.name)).collect()
        });
    let mut fatal = None;
    let active: Vec<Active> = crate::plugin::cops()
        .iter()
        .enumerate()
        .filter(|&(i, r)| selected(r.name) && !only_redundant && cfg.team_has_plugin(PLUGINS[i]))
        .filter_map(|(i, r)| {
            if PLUGINS[i].is_some() && cfg.missing_default_config_for(r.name) {
                return None;
            }
            let c = cfg.cop_at(i, r.name);
            let (mut min, max) = r.cop.ruby_range();
            // rubocop-rails: `Style::HashExcept.minimum_target_ruby_version(2.0)` once it is loaded.
            if r.name == "Style/HashExcept" && rails {
                min = 2.0;
            }
            let ruby_ok = min <= cfg.target_ruby && cfg.target_ruby <= max;
            // Base#relevant_file?: target_satisfies_all_gem_version_requirements? (railties).
            let rails_ok = r.cop.min_rails() == 0.0 || cfg.target_rails_version() >= r.cop.min_rails();
            // Team#roundup_relevant_cops: excluded_file? (Include/Exclude, the gem requirements)
            // first, then an enable directive opts the cop in past both `Enabled` and the target
            // Ruby range.
            let on = opted_in.contains(&r.name) || (c.enabled && ruby_ok);
            // A cop whose class a `require:`d local file defines or reopens runs in RuboCop (#801).
            let native = !crate::helpers::cop_registry::is_custom(r.name);
            if on
                && rails_ok
                && fatal.is_none()
                && let Some(v) = c
                    .get("Include")
                    .filter(|v| !matches!(v, Value::Null | Value::Bool(false) | Value::Seq(_) | Value::Map(_)))
            {
                fatal = Some(format!("undefined method 'each' for {}", v.receiver()));
            }
            if on && r.name == "RSpecRails/AvoidSetupHook" && fatal.is_none() {
                fatal = crate::helpers::cop_registry::rspec_rails_load_error();
            }
            (on && rails_ok && cfg.relevant(c, path) && native).then_some(Active { name: r.name, cop: r.cop, cfg: c })
        })
        .collect();
    // FilePatterns.new over an `Include` that is no list, or a cop class that does not load, raises
    // outside any cop.
    if fatal.is_some() {
        ABORT.with(|a| *a.borrow_mut() = fatal);
        return (Vec::new(), None, Vec::new());
    }

    let program = result.node();
    // Deliberate difference: RuboCop dies with SystemStackError on very deep nesting; rbcop skips the
    // file with an error instead, so cops (many of them recursive) never see such a tree.
    if too_deep() {
        file_error(format!("rbcop: {}: nested more than {MAX_AST_DEPTH} levels deep, not inspected.", src.path));
        return (Vec::new(), None, Vec::new());
    }
    src.root = Some(result.node());
    let mut facts = Facts::default();
    let mut collector = FactCollector { src: &src, facts: &mut facts };
    collector.facts.string_lines = vec![false; src.line_count() + 2];
    collector.visit(&program);
    let pn = program.as_program_node().unwrap();
    let first_code = pn.statements().body().iter().next().map(|n| n.location().start_offset());
    facts.first_code = first_code;
    // Registry#enabled loads a lazy cop's file only when the cop is mobilized and enabled.
    // ponytail: per file; in RuboCop resolv stays loaded once any earlier file's config, or a
    // directive naming the cop, loaded Style/IpAddresses (docs/known-gaps.md).
    facts.resolv_loaded = selected("Style/IpAddresses") && cfg.cop_enabled("Style/IpAddresses");
    if directives::may_have_directives(src.text) {
        // Registry#disabled_names of the --only/--except filtered registry (only directives read
        // it, so a file without one skips the scan of every cop name, #388).
        let config_disabled: Vec<&'static str> = crate::helpers::cop_registry::REGISTRY
            .iter()
            .copied()
            .filter(|&c| selected(c) && !cfg.cop_enabled(c) && !cfg.missing_default_config_for(c))
            .collect();
        // DisableNext needs statement bounds before the cops run (disabled ranges gate `add_fix`).
        let bounds = directives::needs_statement_bounds(&src).then(|| StatementBounds::build(&src, &program));
        let bounds = bounds.unwrap_or_default();
        let code = code_lines(&src, &facts);
        let statement_bounds = |line: usize| bounds.at(line);
        let info = directives::LineInfo { code: &code, statement_bounds: &statement_bounds };
        let cc = directives::analyze(&src, &config_disabled, &info, directives::prevent_style(cfg), warn);
        facts.disabled = directives::disabled_ranges(&cc);
        facts.comment_config = cc;
        facts.code_lines = code;
        facts.config_disabled = config_disabled;
    }
    facts.text = shared.clone();
    if mode.is_some() && autocorrect::disable_uncorrectable() {
        facts.literal_ranges = literal_ranges(&src, &program);
    }
    if mode.is_none() && crate::helpers::lsp::serving() {
        LITERALS.with(|l| *l.borrow_mut() = Some(literal_ranges(&src, &program)));
    }
    // Directives naming an ambiguous cop: see poison_raise.
    let poison = facts.comment_config.poison.clone().filter(|_| !only_redundant);
    if let Some(p) = &poison {
        POISON.with(|s| *s.borrow_mut() = Some((p.warnings.clone(), Vec::new())));
        FORCE.with(|f| *f.borrow_mut() = (force_scopes(&program, src.text.len()), None));
    }
    // VariableForce raises at a match whose regexp has the `s` or `e` option (rubocop-ast's
    // RegexpNode#options has no bit for them, #815): its joining cops add only the offenses of
    // the scopes it left before (`force_raised`).
    let force_raise = active
        .iter()
        .any(|a| FORCE_COPS.contains(&a.name))
        .then(|| crate::helpers::variable_force::encoding_option_match(&program))
        .flatten()
        .map(|at| (force_scopes(&program, src.text.len()), at));
    FORCE_RAISE.with(|r| *r.borrow_mut() = force_raise);
    let mut fixes: Vec<Fixes> = active
        .iter()
        .map(|a| Fixes {
            autocorrect: autocorrect::autocorrect(a.cop.correctable(), a.cfg, mode),
            todo: autocorrect::todo(a.cop.correctable(), a.cfg, mode),
            ..Fixes::default()
        })
        .collect();

    let mut dispatch: Vec<Vec<usize>> = vec![Vec::new(); node_kind::COUNT];
    // Calls go only to the cops that act on their method name (#776); `dispatch[CALL_NODE]` keeps
    // the cops that see every call.
    let mut calls: CallDispatch = Default::default();
    for (i, a) in active.iter().enumerate() {
        for &k in a.cop.kinds() {
            let names = a.cop.restrict_on_send();
            if k == node_kind::CALL_NODE && !names.is_empty() {
                for n in names {
                    calls.entry(n.as_bytes()).or_default().push(i);
                }
            } else {
                dispatch[k].push(i);
            }
        }
    }
    let mut out = Vec::new();
    let mut states: Vec<Option<Box<dyn std::any::Any>>> = (0..active.len()).map(|_| None).collect();
    let mut walker = Walker {
        src: &src,
        facts: &facts,
        config: cfg,
        active: &active,
        dispatch: &dispatch,
        calls: &calls,
        stack: Vec::new(),
        leaf: None,
        out: &mut out,
        states: &mut states,
        fixes: &mut fixes,
    };
    walker.visit(&program);

    for ((a, state), fixes) in active.iter().zip(states.iter_mut()).zip(fixes.iter_mut()) {
        let mut cx = Cx {
            src: &src,
            facts: &facts,
            ancestors: &[],
            cfg: a.cfg,
            config: cfg,
            cop: a.name,
            correctable: a.cop.correctable(),
            out: &mut out,
            state,
            fixes,
        };
        guarded(a.name, &src, None, || a.cop.on_file(&mut cx));
    }
    // VariableForce raised at a match whose regexp has the `s` or `e` option (#815): one cop error.
    if FORCE_RAISE.with(|r| r.take()).is_some() {
        cop_error_at("VariableForce", &src, None);
    }
    // RSpec/LeakyLocalVariable raised leaving a VariableForce scope: the force's walk ended there
    // for every joining cop, so their offenses from scopes left later are not added (#631).
    if let Some(cut) = FORCE_CUT.with(|c| c.take()) {
        let scopes = force_scopes(&program, src.text.len());
        // (its own offenses are those it added before the raise)
        out.retain(|o| match force_offense_key(&scopes, o.cop, o.start, &o.message) {
            Some((key, _)) => key <= cut || o.cop == "RSpec/LeakyLocalVariable",
            None => true,
        });
    }
    if let Some(p) = poison {
        // The VariableForce investigation ended at its first raising hook: one cop error, for that
        // joining cop, without a location (Force::HookError), after one comment config analysis.
        if let Some((_, cop)) = FORCE.with(|f| std::mem::take(&mut *f.borrow_mut()).1) {
            directives::push_warnings(&p.warnings);
            cop_error_at(cop, &src, None);
        }
        // Team#process_errors prints the cop errors after the investigation; then
        // Runner#check_for_redundant_disables? analyzes once more (unless --except names the
        // directive cop) and the AmbiguousCopName ends the run.
        let errors = POISON.with(|s| s.borrow_mut().take()).map(|(_, e)| e).unwrap_or_default();
        directives::push_warnings(&errors);
        if !EXCEPT_REDUNDANT.load(std::sync::atomic::Ordering::Relaxed) {
            directives::push_warnings(&p.warnings);
            ABORT.with(|a| *a.borrow_mut() = Some(format!("Error: {}", p.message)));
        }
        return (Vec::new(), None, Vec::new());
    }

    dedup(&mut out);
    // Parser's Range#last_line is the line of end_pos.
    let span = |o: &Offense| (o.cop, src.line_of(o.start), src.line_of(o.end.max(o.start)));
    // Status :disabled (Base#add_offense): not correctable, with the directive's reason.
    let suppress = |list: Vec<Offense>, disabled: &mut Vec<Offense>| -> Vec<Offense> {
        let (off, kept): (Vec<Offense>, Vec<Offense>) = list.into_iter().partition(|o| {
            let s = span(o);
            directives::suppressed(&facts.disabled, s.0, s.1, s.2)
        });
        disabled.extend(off.into_iter().map(|mut o| {
            let s = span(&o);
            o.disabled = true;
            o.correctable = false;
            // add_global_offense passes no justification.
            o.justification =
                if o.global { None } else { directives::justification(&src, &facts.comment_config, s.0, s.1, s.2) };
            o
        }));
        kept
    };
    let mut disabled: Vec<Offense> = Vec::new();
    out = suppress(out, &mut disabled);

    let errors_after_cops = file_errors_len();
    // Runner#add_redundant_disables: offenses_to_check are all offenses, the disabled ones included.
    let checked: Option<Vec<Span>> = match redundant {
        Redundant::Own if mode.is_none() => Some(out.iter().chain(&disabled).map(span).collect()),
        Redundant::Only(c) => Some(c.to_vec()),
        _ => None,
    };
    let mut redundant_fix = None;
    let rcfg = cfg.cop(REDUNDANT_DISABLE);
    if let Some(checked) = checked
        && selected(REDUNDANT_DISABLE)
        && (rcfg.enabled || opted_in.contains(&REDUNDANT_DISABLE))
        && cfg.relevant(rcfg, path)
        && (!facts.disabled.is_empty() || !facts.comment_config.detached.is_empty())
    {
        let mut fixes = Fixes {
            autocorrect: mode.is_some_and(|m| autocorrect::cop_autocorrects(rcfg, m)),
            todo: autocorrect::todo(true, rcfg, mode),
            ..Fixes::default()
        };
        let (mut found, mut state) = (Vec::new(), None);
        let mut cx = Cx {
            src: &src,
            facts: &facts,
            ancestors: &[],
            cfg: rcfg,
            config: cfg,
            cop: REDUNDANT_DISABLE,
            correctable: true,
            out: &mut found,
            state: &mut state,
            fixes: &mut fixes,
        };
        guarded(REDUNDANT_DISABLE, &src, None, || {
            crate::cops::lint_redundant_cop_disable_directive::check(&mut cx, &checked)
        });
        out.extend(suppress(found, &mut disabled));
        redundant_fix = fixes.corrector;
    }

    let mut corrector = None;
    if mode.is_some() {
        let mut by_cop: Vec<(&'static str, Corrector)> =
            active.iter().zip(fixes).filter_map(|(a, f)| Some((a.name, f.corrector?))).collect();
        by_cop.extend(redundant_fix.map(|c| (REDUNDANT_DISABLE, c)));
        corrector = autocorrect::collate(by_cop, shared.clone());
        if corrector.is_some() && !only_redundant {
            // Team#investigate_with_corrector: the other cops do not run in a correcting iteration.
            let correcting: Vec<&str> = active
                .iter()
                .filter(|a| autocorrect::correcting(a.cop.correctable(), a.cfg, mode))
                .map(|a| a.name)
                .collect();
            out.retain(|o| correcting.contains(&o.cop));
            disabled.retain(|o| correcting.contains(&o.cop));
            // Nor do they raise there: only the correcting cops' errors count for this pass.
            FILE_ERRORS.with(|e| {
                let mut i = 0;
                e.borrow_mut().retain(|(cop, _, _)| {
                    i += 1;
                    i <= errors_before || cop.as_deref().is_none_or(|c| correcting.contains(&c))
                })
            });
        }
    }
    for o in out.iter_mut().chain(disabled.iter_mut()) {
        let c = cfg.cop(o.cop);
        // custom_severity warns for each offense
        if c.severity.is_none()
            && let Some(name) = c.get("Severity").filter(|v| !matches!(v, Value::Null | Value::Bool(false)))
        {
            let name = crate::config::validator::to_s(name);
            let warning = format!(
                "Warning: Invalid severity '{name}'. Valid severities are info, refactor, convention, warning, error, \
                 fatal."
            );
            FILE_ERRORS.with(|e| e.borrow_mut().push((None, warning, true)));
        }
        // find_severity: the configured Severity, else one the cop passed to add_offense (any
        // but the Convention placeholder), else the department default.
        o.severity = c
            .severity
            .unwrap_or_else(|| if o.severity == Severity::Convention { default_severity(o.cop) } else { o.severity });
        o.correctable &= autocorrect_allowed(c);
        // Base#new_offense: `AutoCorrect: false` reports no corrections; the corrector stays for
        // an editor's quick fix.
        if !crate::helpers::lsp::serving() && disabled_autocorrect(c) {
            o.edits = None;
        }
    }
    // CommentConfig#cop_disabled_line_ranges analyzes lazily and the `no department given`
    // warnings print then: during the investigation when a cop reads it (comment_config_read),
    // so before Team#process_errors prints the cop errors; else in
    // Runner#check_for_redundant_disables?, after them, which reaches only the source the loop
    // ended with and returns before analyzing when --except names the directive cop. A correcting
    // iteration read it unless --ignore-disable-comments: its offenses asked enabled_lines?.
    // ponytail: a loop rerun after Lint/RedundantCopDisableDirective corrects that ends with a
    // source already seen is not checked again, so an unread last iteration there would print nothing.
    let warnings = directives::take_warnings_since(warned_before);
    let read = COMMENTS_READ.with(|r| r.get()) || (corrector.is_some() && !directives::ignoring_disable_comments());
    let checked_after = only_redundant
        || ((mode.is_none() || corrector.is_none()) && !EXCEPT_REDUNDANT.load(std::sync::atomic::Ordering::Relaxed));
    if read || checked_after {
        let at = if read { errors_before } else { errors_after_cops };
        FILE_ERRORS.with(|e| {
            let mut e = e.borrow_mut();
            let at = at.min(e.len());
            e.splice(at..at, warnings.into_iter().map(|w| (None, w, true)));
        });
    }
    (out, corrector, disabled)
}

/// Lint/Syntax on a file that does not parse: RuboCop runs only it, one offense per diagnostic.
fn lint_syntax_offenses(
    errors: Vec<(usize, usize, String)>,
    src: &Source,
    warn: bool,
    selected: &dyn Fn(&str) -> bool,
    cfg: &Resolved,
    path: &Path,
    mode: Option<Mode>,
) -> Vec<Offense> {
    // ponytail: without a tree there are no statement bounds, so a detached disable-next or
    // enable-next warns here where RuboCop's would not.
    if warn && directives::may_have_directives(src.text) {
        for c in &src.comments {
            if let Some(d) = directives::parse(src.slice(c.start, c.end)).filter(|d| d.mode != "pop") {
                directives::warn_unqualified(src, &d);
            }
        }
    }
    // RuboCop runs only Lint/Syntax on a file that does not parse, one offense per diagnostic,
    // and does so even under --only (which always lists it); not under -x or the style-guide
    // filter, which leave it out.
    if !selected("Lint/Syntax") || !cfg.relevant(cfg.cop("Lint/Syntax"), path) {
        return Vec::new();
    }
    let ruby = format_ruby_version(cfg.target_ruby);
    // --disable-uncorrectable: status :corrected_with_todo (no corrector applies to a file that does
    // not parse).
    let todo = autocorrect::todo(false, cfg.cop("Lint/Syntax"), mode);
    let mut out: Vec<Offense> = errors
        .into_iter()
        .map(|(start, end, msg)| (start, end, msg, (start, end) == crate::syntax::GLOBAL))
        .map(|(start, end, msg, global)| Offense {
            start: if global { 0 } else { start },
            end: if global { 0 } else { end },
            cop: "Lint/Syntax",
            // Lint/Syntax#add_offense_from_diagnostic: no parser line under LSP (--editor-mode).
            message: if global || crate::helpers::lsp::enabled() {
                msg
            } else {
                format!(
                    "{msg}\n(Using Ruby {ruby} parser; configure using `TargetRubyVersion` parameter, under `AllCops`)"
                )
            },
            severity: Severity::Fatal,
            correctable: false,
            global,
            corrected: todo,
            source: None,
            disabled: false,
            justification: None,
            todo,
            edits: None,
        })
        .collect();
    // The parser translation layer reports one diagnostic per range; Prism can stack two
    // (`unexpected '+'` and `expected a receiver for unary +`), and only the first survives.
    let mut seen = std::collections::HashSet::new();
    out.retain(|o| seen.insert((o.start, o.end)));
    // Then Runner's uniq (same position and message, any range), as for every cop.
    dedup(&mut out);
    out
}

/// The parser gem's syntax errors on a source Prism parsed (below Ruby 3.3): the grammar failure
/// the parser gem reaches, the semantic errors before it, and where its lexer stops.
fn parser_gem_errors(
    result: &ruby_prism::ParseResult,
    tokens: &[ruby_prism::Token],
    text: &str,
    target_ruby: f64,
    accepted_offsets: &[usize],
    lexer_errors: crate::legacy_syntax::Found,
) -> Vec<(usize, usize, String)> {
    let kept = |e: &ruby_prism::Diagnostic| !tolerated(e, true, target_ruby, text, accepted_offsets);
    // `nil = 1`, `self += 1`: the builder's error at the keyword, not Prism's at the operator and
    // after it.
    let keyword_targets: Vec<(usize, usize, usize)> = result
        .errors()
        .filter_map(|e| crate::legacy_syntax::keyword_target(e.type_name(), e.location().start_offset(), tokens))
        .collect();
    let of_keyword_target = |e: &ruby_prism::Diagnostic| {
        let at = e.location().start_offset();
        keyword_targets.iter().any(|&(_, operator, after)| {
            at == operator || (at == after && e.type_name() == "expect_eol_after_statement")
        })
    };
    let class_names: Vec<usize> = result
        .errors()
        .filter(|e| matches!(e.type_name(), "class_name" | "module_name"))
        .map(|e| e.location().start_offset())
        .collect();
    let interpolated_keys: Vec<usize> = result
        .errors()
        .filter(|e| e.type_name() == "pattern_hash_key_interpolated")
        .map(|e| e.location().end_offset())
        .collect();
    let kept = |e: &ruby_prism::Diagnostic| {
        kept(e)
            && !of_keyword_target(e)
            // Prism gives up on the pattern after an interpolated key; the builder's error is all.
            && !(e.type_name() == "expect_in_delimiter" && interpolated_keys.contains(&e.location().start_offset()))
            // `class ::foo`: the name is the builder's error, not the grammar's.
            && !(e.type_name() == "constant_path_colon_colon_constant"
                && class_names.contains(&e.location().start_offset()))
    };
    let fatal = |e: &ruby_prism::Diagnostic| {
        crate::legacy_syntax::bare_variable(e.type_name(), e.location().start_offset(), text)
    };
    let fatal_at = result.errors().filter(|e| kept(e) && fatal(e)).map(|e| e.location().start_offset()).min();
    // A string left open at the end of the file: the lexer's fatal string_eof at its opener,
    // whatever the parser reported before.
    // `%` and a multibyte character no other `%` form takes: Prism 2.x rejects it (`invalid_percent`),
    // the parser gem's lexer takes the character as the delimiter of a string, left open when it
    // does not come again.
    let multibyte_percent = result.errors().filter(|e| e.type_name() == "invalid_percent").find_map(|e| {
        let at = e.location().start_offset();
        let delimiter = text.get(at + 1..)?.chars().next().filter(|c| !c.is_ascii() && !c.is_alphanumeric())?;
        (!text[at + 1 + delimiter.len_utf8()..].contains(delimiter)).then_some((at, at))
    });
    let open_literal = crate::legacy_syntax::unterminated_literal(result.errors().map(|e| e.type_name()), tokens)
        .or(multibyte_percent);
    let open_string = open_literal.map(|o| o.1);
    let semantic_kind = |e: &ruby_prism::Diagnostic| {
        let (k, l) = (e.type_name(), e.location());
        // Up to 2.5 a lonely `else` left after `useless_elses` (a second one) fails the grammar.
        (crate::syntax::is_semantic(k)
            && k != "string_literal_eof"
            && !(k == "begin_lonely_else" && target_ruby < 2.6)
            && crate::legacy_syntax::class_name_failure(k, l.start_offset(), l.end_offset(), tokens).is_none())
            // From 3.2 the grammar has a bare `*` argument.
            || (k == "expect_expression_after_star" && target_ruby >= 3.2)
    };
    let seed = result
        .errors()
        .filter(|e| kept(e) && !semantic_kind(e) && !fatal(e) && e.type_name() != "string_literal_eof")
        .map(|e| {
            crate::legacy_syntax::failure_offset(
                e.type_name(),
                e.location().start_offset(),
                e.location().end_offset(),
                tokens,
            )
        })
        .min();
    // The parser gem reports semantic errors as it reduces, so only those before its first
    // grammar failure on Prism's syntax error.
    let cut = seed.unwrap_or(usize::MAX);
    let mut actions: Vec<usize> = Vec::new();
    // Circular argument references: the simulation reports them where the parser reads them.
    let mut circular: Vec<(usize, usize)> = Vec::new();
    // Numbered parameters (2.7+): the parser gem's per-identifier errors come from the tree
    // walk below, in place of Prism's; Prism's reserved-name errors stay where the walk has
    // nothing (parameters named `_1`).
    let numbered = if target_ruby >= 2.7 {
        crate::syntax::numbered_parameter_errors(&result.node(), target_ruby)
    } else {
        Vec::new()
    };
    let numbered_kind = |e: &ruby_prism::Diagnostic| {
        let k = e.type_name();
        k.starts_with("numbered_parameter_")
            || k == "expression_not_writable_numbered"
            || (k == "parameter_numbered_reserved" && numbered.iter().any(|n| n.0 == e.location().start_offset()))
    };
    let mut semantic: Vec<_> = result
        .errors()
        .filter(|e| kept(e) && semantic_kind(e) && !fatal(e) && !numbered_kind(e) && e.location().start_offset() < cut)
        .filter_map(|e| {
            let (s, end) = crate::legacy_syntax::semantic_location(
                e.type_name(),
                e.location().start_offset(),
                e.location().end_offset(),
                tokens,
                text,
            );
            if e.type_name() == "parameter_circular" {
                circular.push((s, end));
                return None;
            }
            let kind = crate::syntax::parser_gem_kind(e.type_name());
            let t = crate::syntax::translate(kind, &String::from_utf8_lossy(e.message()), s, end, text);
            actions.push(t.1);
            Some(t)
        })
        .collect();
    for e in numbered.into_iter().filter(|e| e.0 < cut) {
        actions.push(e.1);
        semantic.push(e);
    }
    for &(s, operator, _) in keyword_targets.iter().filter(|t| t.0 < cut) {
        let end = tokens.iter().find(|t| t.start == s).map_or(operator, |t| t.end);
        actions.push(end);
        semantic.push((s, end, "cannot assign to a keyword".to_string()));
    }
    let (escapes, bad_escape) = crate::legacy_escapes::errors(tokens, text, target_ruby);
    let (regexps, symbol) = crate::syntax::literal_errors(&result.node(), text, target_ruby);
    let raised = symbol.map(|(at, message)| (at, crate::legacy_escapes::Stop::Raised(message)));
    let bad_literal = [bad_escape, raised].into_iter().flatten().min_by_key(|e| e.0);
    let literal_at = bad_literal.as_ref().map_or(usize::MAX, |e| e.0);
    semantic.extend(escapes.into_iter().filter(|e| e.0 < cut).map(|(start, end, m)| (start, end, m.to_string())));
    // Onigmo compile errors of static regexps: semantic errors too (the builder's diagnostic).
    for e in regexps.into_iter().filter(|e| e.0 < cut && e.1 <= literal_at) {
        actions.push(e.1);
        semantic.push(e);
    }
    actions.sort_unstable();
    let (diags, relexed) =
        crate::legacy_syntax::diagnostics(&result.node(), tokens, text, target_ruby, seed, &actions, &circular);
    // Where racc gave up (an empty message): the lexer never gets further. From `relexed` on it reads
    // other tokens than these.
    let stopped = diags.iter().find(|d| d.2.is_empty()).map(|d| d.0);
    let lexed = |o: &usize| stopped.is_none_or(|s| *o <= s) && *o < relexed;
    let bad_literal = bad_literal.filter(|e| lexed(&e.0));
    // A string left open is found last, at the end of the file.
    let open_string = open_string.filter(|s| lexed(s) && bad_literal.is_none());
    let fatal_at = fatal_at.filter(lexed);
    // A tolerated `<<''` (ended by the end of the file) counts only on a last line without a
    // newline, where the parser gem never starts the heredoc.
    let heredoc_term: Vec<usize> = result
        .errors()
        .filter(|e| e.type_name() == "heredoc_term")
        .filter(|e| kept(e) || !text.as_bytes()[e.location().end_offset()..].contains(&b'\n'))
        .map(|e| e.location().start_offset())
        .collect();
    let heredoc = crate::legacy_syntax::unterminated_heredoc(tokens, text, &heredoc_term).filter(|h| lexed(&h.0));
    let mut errors: Vec<(usize, usize, String)> = diags
        .into_iter()
        .filter(|d| !d.2.is_empty())
        .map(|(s, e, msg)| crate::syntax::translate("", &msg, s, e, text))
        .chain(semantic)
        .chain(lexer_errors.into_iter().filter(|e| lexed(&e.0)))
        .collect();
    // Whichever stops the parser gem's lexer first (an open string before an `@` on its offset).
    let first = [
        open_string.map(|s| (s, 0)),
        fatal_at.map(|f| (f, 1)),
        heredoc.as_ref().map(|h| (h.0, 2)),
        bad_literal.as_ref().map(|e| (e.0, 3)),
    ]
    .into_iter()
    .flatten()
    .min();
    match first {
        Some((f, 3)) => {
            // Prism may have found the literal open.
            let f = open_literal.map_or(f, |o| f.min(o.0));
            errors.retain(|e| e.0 < f);
            errors.push(match bad_literal {
                Some((_, crate::legacy_escapes::Stop::Fatal(start, end, message))) => (start, end, message.to_string()),
                Some((_, crate::legacy_escapes::Stop::Raised(message))) => {
                    (crate::syntax::GLOBAL.0, crate::syntax::GLOBAL.1, message)
                }
                None => unreachable!("the literal found first"),
            });
        }
        Some((f, 1)) => {
            errors.retain(|e| e.0 < f);
            errors.push((f, f + 1, format!("unexpected `{}'", text.get(f..f + 1).unwrap_or(""))));
        }
        Some((s, 0)) => {
            let outer = open_literal.map_or(s, |o| o.0);
            errors.retain(|e| e.0 < outer);
            errors.push((s, s + 1, "unterminated string meets end of file".to_string()));
        }
        Some((s, _)) => {
            errors.retain(|e| e.0 < s);
            errors.extend(heredoc.into_iter().flat_map(|h| h.1));
        }
        None => {}
    }
    errors
}

thread_local! {
    static IN_COP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Start of the node the running cop callback was given (None in on_file): where
    /// Commissioner#with_cop_error_handling locates an error.
    static VISITING: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

thread_local! {
    /// Runner#errors: the cop errors recorded on this thread, for the end-of-run summary and the
    /// exit status. A worker hands a file's errors over with its result (`take_errors`), and the
    /// reporting loop keeps them (`keep_errors`) only for the result it reports: RuboCop never
    /// inspects the files after the one a run stops at, nor a file twice.
    static ERRORS: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Print a cop error now (Commissioner) and keep it for the summary.
pub fn cop_error(cop: &str, src: &Source, at: usize) {
    cop_error_at(cop, src, Some(at));
}

/// A cop error at the node being visited (Team#process_errors: `path:line:column`, or the bare
/// path for a callback without a node, such as on_new_investigation).
pub fn cop_error_at(cop: &str, src: &Source, at: Option<usize>) {
    // rubocop-rspec's TopLevelGroup cops run from on_new_investigation, whose errors Team reports
    // without a location; rbcop runs them as node cops. So does RSpec/LeakyLocalVariable, a
    // VariableForce cop (its hooks run from the force's on_new_investigation), and
    // Style/DirectiveScope (an on_new_investigation cop that rbcop runs on the program node).
    const ON_NEW_INVESTIGATION: &[&str] = &[
        "Metrics/BlockNesting",
        "RSpec/DescribeClass",
        "RSpec/DescribeMethod",
        "RSpec/InstanceVariable",
        "RSpec/LeakyLocalVariable",
        "RSpec/MultipleDescribes",
        "RSpec/NestedGroups",
        "RSpec/RepeatedSubjectCall",
        "RSpec/SpecFilePathFormat",
        "RSpec/SpecFilePathSuffix",
        "RSpec/SubjectStub",
        "Style/DirectiveScope",
    ];
    let at = at.filter(|_| !ON_NEW_INVESTIGATION.contains(&cop));
    let location = match at {
        // Range#line and the 0-based Range#column.
        Some(at) => {
            let (line, col) = crate::formatter::line_col(src.text, at);
            format!("{}:{line}:{}", src.absolute_path(), col - 1)
        }
        None => src.absolute_path(),
    };
    record_error(Some(cop), format!("An error occurred while {cop} cop was inspecting {location}."));
}

/// The running cop callback stands for RuboCop's callback on another node starting at `at` (an
/// `on_args` that rbcop runs while visiting the def or block).
pub fn visit_at(at: usize) {
    VISITING.with(|v| v.set(Some(at)));
}

/// Another callback of the running cop for the node being visited (on_def and on_args, on_block
/// and on_send): a raise in `f` is a cop error of its own at `at`, and the cop's other callbacks
/// still run.
pub fn own_callback(cop: &str, src: &Source, at: Option<usize>, f: impl FnOnce()) {
    if let Err(payload) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        // A panic message, or poison_raise's AmbiguousCopName (#633).
        if !(payload.is::<String>() || payload.is::<&str>() || payload.is::<()>()) {
            std::panic::resume_unwind(payload);
        }
        cop_error_at(cop, src, at);
    }
}

/// The node the running cop callback was given (see VISITING).
pub fn visiting() -> Option<usize> {
    VISITING.with(|v| v.get())
}

thread_local! {
    /// Team#warnings: every RuboCop::Warning a cop raised for the file this thread is linting,
    /// one per raise, in order. The reporting loop prints them when it reaches the file (RuboCop
    /// prints them as it inspects, in target order) and keeps them for the end-of-run summary.
    static FILE_WARNINGS: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Team#handle_warning: a cop's Warning for the file being linted.
pub fn cop_warning(message: &str, src: &Source) {
    FILE_WARNINGS.with(|w| w.borrow_mut().push(format!("{message} (from file: {})", src.absolute_path())));
}

/// The warnings the cops raised on this thread since the last call (one file's, in order).
pub fn take_file_warnings() -> Vec<String> {
    FILE_WARNINGS.with(|w| std::mem::take(&mut *w.borrow_mut()))
}

thread_local! {
    /// The cop errors of the file this thread is linting, printed by the reporting loop when it
    /// reaches the file: RuboCop prints them as it inspects, in target order, and rbcop's workers
    /// finish files in any order.
    /// With the cop that raised, if a cop did; directive warnings (`true`) sit among them where
    /// RuboCop prints them.
    #[allow(clippy::type_complexity)]
    static FILE_ERRORS: std::cell::RefCell<Vec<(Option<String>, String, bool)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The errors `file_error` recorded on this thread since the last call (one file's, in order,
/// with the directive warnings printed among them, flagged `true`), the errors now kept for the
/// summary.
pub fn take_file_errors() -> Vec<(String, bool)> {
    let entries = FILE_ERRORS.with(|e| std::mem::take(&mut *e.borrow_mut()));
    let errors = entries.iter().filter(|e| !e.2).map(|e| e.1.clone());
    ERRORS.with(|e| e.borrow_mut().extend(errors));
    entries.into_iter().map(|e| (e.1, e.2)).collect()
}

fn file_errors_len() -> usize {
    FILE_ERRORS.with(|e| e.borrow().len())
}

/// Record an error for printing with its file (`take_file_errors`) and keep it for the summary
/// (it makes the run fail). In a poisoned file (see `poison_raise`) cop errors wait for the end
/// of the investigation, as Team prints them.
pub fn file_error(msg: String) {
    record_error(None, msg);
}

fn record_error(cop: Option<&str>, msg: String) {
    ERRORED.with(|e| e.set(true));
    let deferred = POISON.with(|p| match &mut *p.borrow_mut() {
        Some((_, errors)) => {
            errors.push(msg.clone());
            true
        }
        None => false,
    });
    if deferred {
        ERRORS.with(|e| e.borrow_mut().push(msg));
    } else {
        FILE_ERRORS.with(|e| e.borrow_mut().push((cop.map(String::from), msg, false)));
    }
}

thread_local! {
    /// An error was recorded on this thread since the last `take_errored` (Runner#errors grew).
    static ERRORED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether an error was recorded on this thread since the last call: the result cache keeps no
/// file whose inspection raised (Runner#save_in_cache).
pub fn take_errored() -> bool {
    ERRORED.with(|e| e.replace(false))
}

thread_local! {
    /// The file being inspected names an ambiguous cop in a directive: the warnings each comment
    /// config analysis prints, and the cop errors so far.
    static POISON: std::cell::RefCell<Option<(Vec<String>, Vec<String>)>> = const { std::cell::RefCell::new(None) };
    /// A cop read the comment config during the current investigation (see comment_config_read).
    static COMMENTS_READ: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// rubocop-rails MigrationFileSkippable: add_offense returns at once (see already_migrated_file).
    static SKIP_OFFENSES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The error that ends the run at the file this thread inspected last.
    static ABORT: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// `--except` names Lint/RedundantCopDisableDirective or Lint (Runner#except_redundant_cop_disable_directive?).
static EXCEPT_REDUNDANT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_except_redundant(on: bool) {
    EXCEPT_REDUNDANT.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// `--display-suppressed`: Runner#file_offenses keeps the offenses directives disabled.
static DISPLAY_SUPPRESSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_display_suppressed(on: bool) {
    DISPLAY_SUPPRESSED.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn display_suppressed() -> bool {
    DISPLAY_SUPPRESSED.load(std::sync::atomic::Ordering::Relaxed)
}

/// A running cop reads CommentConfig#cop_disabled_line_ranges (Base#add_offense's enabled_lines?,
/// Lint/MissingCopEnableDirective, CommentsHelp, StatementModifier, Style/DirectiveScope): the
/// lazy analysis happens now (see the end of `investigate`), and raises in a poisoned file.
pub fn comment_config_read() {
    COMMENTS_READ.with(|r| r.set(true));
    poison_raise(true);
}

/// Whether add_offense is skipped for the file being inspected (MigrationFileSkippable).
pub fn skipping_offenses() -> bool {
    SKIP_OFFENSES.with(|s| s.get())
}

/// CommentConfig#analyze raising AmbiguousCopName (directives::Poison): a cop that reaches the
/// comment config (Base#add_offense, Lint/MissingCopEnableDirective, Lint/CopDirectiveSyntax)
/// raises inside its callback, after the analysis' warnings when `warn`. A no-op elsewhere.
pub fn poison_raise(warn: bool) {
    let poisoned = POISON.with(|p| match &*p.borrow() {
        Some((warnings, _)) => {
            if warn {
                directives::push_warnings(warnings);
            }
            true
        }
        None => false,
    });
    if poisoned {
        // Unwinds to `guarded` (a cop error) without running the panic hook.
        std::panic::resume_unwind(Box::new(()));
    }
}

/// The VariableForce joining cops whose offenses come from its hooks, in team (registry) order.
/// Rails/SaveBang's CREATE_MSG offenses come from its after_leaving_scope; its others, and those
/// of Style/InfiniteLoop and Style/MapIntoArray, from ordinary callbacks.
const FORCE_COPS: &[&str] = &[
    "Lint/ShadowedArgument",
    "Lint/ShadowingOuterLocalVariable",
    "Lint/UnderscorePrefixedVariableName",
    "Lint/UnusedBlockArgument",
    "Lint/UnusedMethodArgument",
    "Lint/UselessAssignment",
    "Rails/SaveBang",
    "RSpec/LeakyLocalVariable",
];

/// The unwind payload of a VariableForce hook raising in a poisoned file (no cop error of its own).
struct ForceHook;

thread_local! {
    /// The end of the VariableForce scope RSpec/LeakyLocalVariable is leaving; left set when its
    /// hook raises there.
    static FORCE_CUT: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

/// RSpec/LeakyLocalVariable entering its after_leaving_scope hook for the scope ending at `end`
/// (None once its investigation finished).
pub fn force_leaving(end: Option<usize>) {
    FORCE_CUT.with(|c| c.set(end));
}

thread_local! {
    /// The VariableForce scopes and the offset VariableForce raises at in the file being inspected.
    #[allow(clippy::type_complexity)]
    static FORCE_RAISE: std::cell::RefCell<Option<(Vec<(usize, usize)>, usize)>> =
        const { std::cell::RefCell::new(None) };
}

/// An offense of a VariableForce joining cop whose force event comes after the point the force
/// raised at (#815): RuboCop never adds it, nor its correction.
pub fn force_raised(cop: &str, at: usize, message: &str) -> bool {
    FORCE_RAISE.with(|r| {
        r.borrow()
            .as_ref()
            .is_some_and(|(scopes, cut)| force_offense_key(scopes, cop, at, message).is_some_and(|(key, _)| key > *cut))
    })
}

/// The force event an offense of a VariableForce joining cop comes from, as (offset, team order):
/// a declaration for Lint/ShadowingOuterLocalVariable, leaving the innermost scope of the offense
/// for the others. None for another cop's offense (or a Rails/SaveBang one from an ordinary
/// callback).
// ponytail: an offense of a variable declared in an outer scope but flagged inside an inner one
// is keyed by the inner scope; only the ordering between force cops depends on it.
fn force_offense_key(scopes: &[(usize, usize)], cop: &str, at: usize, message: &str) -> Option<(usize, usize)> {
    let order = FORCE_COPS
        .iter()
        .position(|c| *c == cop)
        .filter(|_| cop != "Rails/SaveBang" || message.contains("persisted?"))?;
    let offset = if cop == "Lint/ShadowingOuterLocalVariable" {
        at
    } else {
        scopes.iter().filter(|(s, e)| *s <= at && at < *e).map(|(_, e)| *e).min().unwrap_or(usize::MAX)
    };
    Some((offset, order))
}

thread_local! {
    /// In a poisoned file: the VariableForce scopes (start, end), and the first hook to raise as
    /// (event offset, team order, cop).
    #[allow(clippy::type_complexity)]
    static FORCE: std::cell::RefCell<(Vec<(usize, usize)>, Option<((usize, usize), &'static str)>)> =
        const { std::cell::RefCell::new((Vec::new(), None)) };
}

/// The scopes VariableForce enters (def, defs, block, lambda, class, module, sclass, the file).
fn force_scopes(program: &Node, len: usize) -> Vec<(usize, usize)> {
    struct Scopes(Vec<(usize, usize)>);
    impl<'pr> Visit<'pr> for Scopes {
        fn visit_branch_node_enter(&mut self, node: Node<'pr>) {
            if matches!(
                node,
                Node::DefNode { .. }
                    | Node::BlockNode { .. }
                    | Node::LambdaNode { .. }
                    | Node::ClassNode { .. }
                    | Node::ModuleNode { .. }
                    | Node::SingletonClassNode { .. }
            ) {
                self.0.push((node.location().start_offset(), node.location().end_offset()));
            }
        }
    }
    let mut s = Scopes(vec![(0, len)]);
    s.visit(program);
    s.0
}

/// Base#add_offense in a poisoned file (see `poison_raise`). RuboCop runs the VariableForce cops
/// as one force before the AST walk: the first hook whose cop adds an offense raises and ends the
/// force for the file, so only that cop errors. rbcop runs them as separate cops, so each raise
/// is a candidate: the earliest force event (a declaration for Lint/ShadowingOuterLocalVariable,
/// leaving the innermost scope of the offense for the others; ties in team order) wins.
pub fn poison_raise_offense(cop: &'static str, at: usize, message: &str) {
    let raised = POISON.with(|p| p.borrow().is_some())
        && FORCE.with(|f| {
            let mut f = f.borrow_mut();
            let Some(key) = force_offense_key(&f.0, cop, at, message) else { return false };
            if f.1.is_none_or(|(k, _)| key < k) {
                f.1 = Some((key, cop));
            }
            true
        });
    if raised {
        std::panic::resume_unwind(Box::new(ForceHook));
    }
    comment_config_read();
}

/// The error that ends the run at the file just inspected on this thread, if any.
pub fn take_abort() -> Option<String> {
    ABORT.with(|a| a.borrow_mut().take())
}

/// Whether the file just inspected on this thread ends the run.
pub fn aborting() -> bool {
    ABORT.with(|a| a.borrow().is_some())
}

/// AST depth beyond which a file is not inspected. Real code stays under 50 (the deepest of the
/// rails, discourse and RuboCop corpora is 46). At this depth every cop, inspecting and correcting,
/// ran in the default 2 MiB thread stack; `STACK_SIZE` is headroom.
pub const MAX_AST_DEPTH: usize = 1000;

/// The stack of a thread that inspects files (main.rs's workers, the library's). Only touched
/// pages are committed.
pub const STACK_SIZE: usize = 64 << 20;

/// The cop errors recorded on this thread (the run's, on the reporting thread), sorted.
pub fn take_errors() -> Vec<String> {
    let mut errors = ERRORS.with(|e| std::mem::take(&mut *e.borrow_mut()));
    // ExecuteRunner#display_error_summary lists one entry per raise, duplicates included.
    errors.sort();
    errors
}

/// Keep errors another thread recorded (`take_errors` there) for this thread's summary.
pub fn keep_errors(errors: Vec<String>) {
    ERRORS.with(|e| e.borrow_mut().extend(errors));
}

/// Whether this thread is running a cop callback (its panics are reported by `guarded`).
pub fn in_cop() -> bool {
    IN_COP.with(|c| c.get())
}

/// Commissioner#with_cop_error_handling: a cop that fails on one node is reported and skipped
/// there, and inspection goes on (other nodes, other cops, other files).
fn guarded(cop: &'static str, src: &Source, at: Option<usize>, f: impl FnOnce()) {
    IN_COP.with(|c| c.set(true));
    VISITING.with(|v| v.set(at));
    let started = PROFILING.load(std::sync::atomic::Ordering::Relaxed).then(std::time::Instant::now);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    if let Some(t) = started {
        COP_TIMES.with(|m| {
            let mut m = m.borrow_mut();
            let e = m.entry(cop).or_default();
            e.0 += t.elapsed();
            e.1 += 1;
        });
    }
    IN_COP.with(|c| c.set(false));
    // The callback may stand for one on another node (`visit_at`).
    let at = VISITING.with(|v| v.replace(None));
    if let Err(payload) = result
        && !payload.is::<ForceHook>()
    {
        cop_error_at(cop, src, at);
    }
}

/// `--profile`: time each cop call (guarded) into COP_TIMES.
static PROFILING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
type CopTimes = std::collections::HashMap<&'static str, (std::time::Duration, u64)>;
static PROFILE: std::sync::Mutex<Option<CopTimes>> = std::sync::Mutex::new(None);

thread_local! {
    /// This thread's time in each cop (and number of calls), until flush_profile.
    static COP_TIMES: std::cell::RefCell<CopTimes> = Default::default();
}

pub fn enable_profiling() {
    PROFILING.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Adds this thread's cop times to the run's (call before the thread ends).
pub fn flush_profile() {
    let mine = COP_TIMES.with(|m| std::mem::take(&mut *m.borrow_mut()));
    if mine.is_empty() {
        return;
    }
    let mut all = PROFILE.lock().unwrap_or_else(|e| e.into_inner());
    let all = all.get_or_insert_with(Default::default);
    for (cop, (time, calls)) in mine {
        let e = all.entry(cop).or_default();
        e.0 += time;
        e.1 += calls;
    }
}

/// The time spent in each cop, slowest first.
pub fn profile() -> Vec<(&'static str, std::time::Duration, u64)> {
    flush_profile();
    let all = PROFILE.lock().unwrap_or_else(|e| e.into_inner()).take().unwrap_or_default();
    let mut v: Vec<_> = all.into_iter().map(|(c, (t, n))| (c, t, n)).collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    v
}

/// Cop::Base#use_corrector: an offense with a corrector is only `[Correctable]` when the cop's
/// `AutoCorrect` is `always`/`true` (the default) or `contextual` (not under `--editor-mode`);
/// `false`/`disabled` turn it off.
/// Base#disabled_autocorrect?: `AutoCorrect: disabled`, or `false`.
fn disabled_autocorrect(cfg: &CopConfig) -> bool {
    use crate::config::value::Value;
    matches!(cfg.get("AutoCorrect"), Some(Value::Bool(false))) || cfg.str("AutoCorrect") == Some("disabled")
}

fn autocorrect_allowed(cfg: &CopConfig) -> bool {
    use crate::config::value::Value;
    match cfg.get("AutoCorrect") {
        None | Some(Value::Bool(true)) => true,
        Some(Value::Str(s)) => s == "always" || (s == "contextual" && !crate::helpers::lsp::holds_contextual()),
        _ => false,
    }
}

/// Prism reports some semantic errors the parser gem accepts (e.g. top-level `yield` in .builder
/// templates, `retry` outside `rescue`, void value expressions such as `x = return 1`: the parser
/// gem has no void-value check; a variable bound in an alternative pattern, `in a | 1`: its
/// grammars through Ruby32 accept it, #559).
// ponytail: only verified ones are tolerated; add more as real code turns them up.
const TOLERATED_ERRORS: &[&str] =
    &["invalid_yield", "invalid_retry_without_rescue", "void_expression", "pattern_capture_in_alternative"];

/// What else Prism finds wrong in the content of a string, symbol or regexp.
const LITERAL_ERRORS: &[&str] = &[
    "invalid_escape_character",
    "invalid_multibyte_escape",
    "invalid_symbol",
    "regexp_encoding_option_mismatch",
    "regexp_escaped_non_ascii_in_utf8",
    "regexp_incompat_char_encoding",
    "regexp_invalid_unicode_range",
    "regexp_non_escaped_mbc",
    "regexp_parse_error",
    "regexp_utf8_char_non_utf8_regexp",
];

/// Prism errors the parser gem accepts for the target (an `else` without `rescue` up to 2.5 is
/// blanked out before Prism parses, see `useless_elses`). Before
/// 2.7 `def m(x = x)` is only a warning (Lint/CircularArgumentReference); before 3.0 `_1 = x` is
/// accepted (Builders::Default#check_reserved_for_numparam; Lint/NumberedParameterAssignment).
/// Before 2.7 `_1` is an ordinary identifier, so Prism's numbered-parameter checks (`|a| a + _1`,
/// `_1` in nested blocks, `_1 = x` in a block that reads `_1`) do not apply.
/// The parser gem also ends a `<<''` heredoc (empty delimiter) at the end of the file, where Prism
/// finds it unterminated. Before 2.5 `return` in a class/module body is accepted (the builder's
/// `invalid_return` check is 2.5+), and below 3.3 in a singleton class body (#640). Before the target that has anonymous forwarding (`&` 3.1, `*`
/// and `**` 3.2) the grammar fails on the argument, with no "no anonymous ... parameter" error.
/// In a block or lambda the parser gem accepts any anonymous argument below 3.3, also one that no
/// parameter list declares or that both the block and the method do (`def m(*)`, `a { |*| b(*) }`).
pub fn tolerated(
    e: &ruby_prism::Diagnostic,
    parser_gem: bool,
    target_ruby: f64,
    text: &str,
    accepted_offsets: &[usize],
) -> bool {
    let kind = e.type_name();
    (parser_gem && TOLERATED_ERRORS.contains(&kind))
        // The parser gem's own checks are `legacy_escapes` and `syntax::literal_errors`.
        || (parser_gem && (kind.starts_with("escape_invalid_") || LITERAL_ERRORS.contains(&kind)))
        || (kind == "return_invalid"
            && (target_ruby < 2.5 || (parser_gem && accepted_offsets.contains(&e.location().start_offset()))))
        || (parser_gem
            && kind.starts_with("argument_no_forwarding_")
            && accepted_offsets.contains(&e.location().start_offset()))
        || (kind == "argument_no_forwarding_ampersand" && target_ruby < 3.1)
        || (matches!(kind, "argument_no_forwarding_star" | "argument_no_forwarding_star_star") && target_ruby < 3.2)
        || (parser_gem
            && matches!(kind, "argument_conflict_ampersand" | "argument_conflict_star" | "argument_conflict_star_star"))
        // The gem's builder rejects int, string, symbol, regexp, array and hash literals only.
        || (parser_gem && kind == "singleton_for_literals" && {
            let source = &text[e.location().start_offset()..e.location().end_offset()];
            let number = source.trim_start_matches(['-', '+']);
            source.starts_with(['`']) || source.starts_with("%x") || source.starts_with("<<") && source.ends_with('`')
                || number.starts_with(|c: char| c.is_ascii_digit())
                    && (number.ends_with(['r', 'i'])
                        || !number.starts_with("0x") && !number.starts_with("0X") && number.contains(['.', 'e', 'E']))
        })
        || (kind == "parameter_circular" && target_ruby < 2.7)
        || (kind == "parameter_numbered_reserved" && target_ruby < 3.0)
        || ((kind.starts_with("numbered_parameter_") || kind == "expression_not_writable_numbered")
            && target_ruby < 2.7)
        // Prism 2.x rejects `CONST ||= 1` in a def too; the parser gem's simulation reports it
        // (`legacy_syntax::diagnostics`), with its own recovery.
        || (parser_gem && kind == "write_target_in_method" && is_constant_op_assign(text, e.location().start_offset()))
        || (parser_gem && e.message().starts_with(b"unterminated heredoc; can't find string \"\"") && {
            // The parser gem ends the heredoc at the empty line after a final newline (a line of
            // spaces and tabs before it is rewritten into an empty line by `parse_for_target`).
            text.ends_with('\n')
        })
}

/// Whether `text` at `at` is a constant assigned with an operator (`C ||= 1`, `A::B += 1`), not `=`.
fn is_constant_op_assign(text: &str, at: usize) -> bool {
    let rest = text.get(at..).unwrap_or("");
    let name_end = rest.find(|c: char| !(c.is_alphanumeric() || c == '_' || c == ':')).unwrap_or(rest.len());
    let op = rest[name_end..].trim_start_matches([' ', '\t']);
    let sym = op.find(|c: char| c.is_whitespace()).map_or(op, |i| &op[..i]);
    sym.len() > 1 && sym.ends_with('=') && !matches!(sym, "==" | "===" | "=~" | "=>")
}

/// Up to Ruby 2.5 the parser gem only warns (`useless_else`) about an `else` without `rescue` in a
/// `begin`, def, class, module or singleton class body, and from 2.5 in a do/end block's (not a
/// lambda's); a second `else`, or one after `ensure`, is a syntax error. Prism rejects such a
/// file and recovers by what encloses the body (closing it at the `else` inside an `if` or
/// `begin`, taking it as the `if`'s, #625, #630), so the owner comes from the tokens: a stack of
/// the constructs they open. The offsets of the `else` keywords that are this warning, when
/// Prism rejects the file (`errors`), so a file Prism accepts is never changed.
/// ponytail: keyword and brace constructs only; an endless def (Ruby 3.0+) leaves the stack off.
pub fn useless_elses(tokens: &[ruby_prism::Token], errors: bool, target_ruby: f64) -> Vec<usize> {
    if !errors {
        return Vec::new();
    }
    #[derive(PartialEq)]
    enum Owner {
        /// begin, def, class, module (a `bodystmt`)
        Body,
        DoBlock,
        /// if, unless, case: an `else` of their own
        Branch,
        /// while, until, for, a lambda, braces, an interpolation: no `else`
        Other,
    }
    // (owner, rescue seen, else or ensure seen)
    let mut stack: Vec<(Owner, bool, bool)> = Vec::new();
    let mut out = Vec::new();
    let (mut prev, mut lambda) = ("", false);
    for t in tokens {
        if matches!(t.kind, "COMMENT" | "IGNORED_NEWLINE" | "EMBDOC_BEGIN" | "EMBDOC_LINE" | "EMBDOC_END") {
            continue;
        }
        // A keyword spelled as a method name or symbol (`x.end`, `def end`, `:class`) opens nothing.
        let kind = if matches!(prev, "SYMBOL_BEGIN" | "DOT" | "AMPERSAND_DOT" | "KEYWORD_DEF") { "" } else { t.kind };
        match kind {
            "KEYWORD_BEGIN" | "KEYWORD_DEF" | "KEYWORD_CLASS" | "KEYWORD_MODULE" => {
                stack.push((Owner::Body, false, false))
            }
            "KEYWORD_DO" | "KEYWORD_DO_BLOCK" => {
                stack.push((if lambda { Owner::Other } else { Owner::DoBlock }, false, false))
            }
            "KEYWORD_IF" | "KEYWORD_UNLESS" | "KEYWORD_CASE" => stack.push((Owner::Branch, false, false)),
            "KEYWORD_WHILE"
            | "KEYWORD_UNTIL"
            | "KEYWORD_FOR"
            | "BRACE_LEFT"
            | "BRACE_LEFT_ARGUMENT"
            | "BRACE_LEFT_HASH"
            | "LAMBDA_BEGIN"
            | "EMBEXPR_BEGIN" => stack.push((Owner::Other, false, false)),
            "KEYWORD_END" | "BRACE_RIGHT" | "EMBEXPR_END" => {
                stack.pop();
            }
            "KEYWORD_RESCUE" | "KEYWORD_ENSURE" | "KEYWORD_ELSE" => {
                if let Some(f) = stack.last_mut() {
                    let body = f.0 == Owner::Body || (f.0 == Owner::DoBlock && target_ruby >= 2.5);
                    if kind == "KEYWORD_ELSE" && body && !f.1 && !f.2 {
                        out.push(t.start);
                    }
                    if kind == "KEYWORD_RESCUE" {
                        f.1 = true;
                    } else {
                        f.2 = true;
                    }
                }
            }
            _ => {}
        }
        lambda = match t.kind {
            "MINUS_GREATER" => true,
            "KEYWORD_DO" | "KEYWORD_DO_BLOCK" | "KEYWORD_DO_LAMBDA" | "LAMBDA_BEGIN" => false,
            _ => lambda,
        };
        prev = t.kind;
    }
    out
}

/// Cop::Base#default_severity.
pub fn default_severity(cop: &str) -> Severity {
    if cop == "Lint/Syntax" {
        Severity::Fatal
    } else if cop.starts_with("Lint/") || cop.starts_with("Security/") {
        // Cop::Base::DEPARTMENT_SEVERITIES
        Severity::Warning
    } else if cop.starts_with("Metrics/") {
        Severity::Refactor
    } else {
        Severity::Convention
    }
}

fn same(a: &Node, b: &Node) -> bool {
    let (la, lb) = (a.location(), b.location());
    node_kind::of(a) == node_kind::of(b) && la.start_offset() == lb.start_offset() && la.end_offset() == lb.end_offset()
}

/// Method name -> indices in `active` of the cops that declared it (`Cop::restrict_on_send`).
type CallDispatch = std::collections::HashMap<&'static [u8], Vec<usize>, crate::config::FnvBuild>;

struct Walker<'s, 'pr, 'c> {
    src: &'s Source<'s>,
    facts: &'s Facts,
    config: &'s Resolved,
    active: &'s [Active<'c>],
    dispatch: &'s [Vec<usize>],
    calls: &'s CallDispatch,
    stack: Vec<Node<'pr>>,
    leaf: Option<Node<'pr>>,
    out: &'s mut Vec<Offense>,
    states: &'s mut [Option<Box<dyn std::any::Any>>],
    fixes: &'s mut [Fixes],
}

impl<'pr> Walker<'_, 'pr, '_> {
    fn dispatch(&mut self, node: &Node<'pr>) {
        let kind = node_kind::of(node);
        // A hash pattern key without a value (`in {a:}`, `in {"a":}`) is the parser gem's
        // match_var, no `sym`: no cop sees a symbol there (#548).
        if kind == node_kind::SYMBOL_NODE && self.pattern_key() {
            return;
        }
        let all: &[usize] = &self.dispatch[kind];
        let named: &[usize] = match node {
            Node::CallNode { .. } => self.calls.get(node.as_call_node().unwrap().name().as_slice()).map_or(&[], |v| v),
            _ => &[],
        };
        if all.is_empty() && named.is_empty() {
            return;
        }
        // A cop error is located at the parser node: a `block` starts at its send (or `super`),
        // the `begin` of parenthesized statements at the parenthesis.
        let mut at = node.location().start_offset();
        if let Some(p) = self.stack.last()
            && match kind {
                node_kind::BLOCK_NODE => {
                    matches!(p, Node::CallNode { .. } | Node::SuperNode { .. } | Node::ForwardingSuperNode { .. })
                }
                node_kind::STATEMENTS_NODE => matches!(p, Node::ParenthesesNode { .. }),
                _ => false,
            }
        {
            at = p.location().start_offset();
        }
        // Both lists are in `active` order; merge them so cops still run in that order.
        let (mut x, mut y) = (0, 0);
        while x < all.len() || y < named.len() {
            let i = if y == named.len() || (x < all.len() && all[x] < named[y]) {
                x += 1;
                all[x - 1]
            } else {
                y += 1;
                named[y - 1]
            };
            self.run(i, node, at);
        }
    }

    fn run(&mut self, i: usize, node: &Node<'pr>, at: usize) {
        let a = &self.active[i];
        let mut cx = Cx {
            src: self.src,
            facts: self.facts,
            ancestors: &self.stack,
            cfg: a.cfg,
            config: self.config,
            cop: a.name,
            correctable: a.cop.correctable(),
            out: self.out,
            state: &mut self.states[i],
            fixes: &mut self.fixes[i],
        };
        guarded(a.name, self.src, Some(at), || a.cop.on_node(&mut cx, node));
    }

    /// The node being dispatched is the key of a valueless hash pattern pair.
    fn pattern_key(&self) -> bool {
        let n = self.stack.len();
        n >= 2
            && self.stack[n - 1].as_assoc_node().is_some_and(|a| a.value().as_implicit_node().is_some())
            && self.stack[n - 2].as_hash_pattern_node().is_some()
    }

    /// For node types Prism's default visitor reaches without the enter/leave hooks.
    fn branch(&mut self, node: Node<'pr>, walk: impl FnOnce(&mut Self)) {
        if self.stack.last().is_some_and(|top| same(top, &node)) {
            walk(self);
        } else {
            self.visit_branch_node_enter(node);
            walk(self);
            self.visit_branch_node_leave();
        }
    }

    fn leaf(&mut self, node: Node<'pr>) {
        if !self.leaf.as_ref().is_some_and(|l| same(l, &node)) {
            self.dispatch(&node);
        }
    }
}

impl<'pr> Visit<'pr> for Walker<'_, 'pr, '_> {
    fn visit_branch_node_enter(&mut self, node: Node<'pr>) {
        self.dispatch(&node);
        self.stack.push(node);
    }

    fn visit_branch_node_leave(&mut self) {
        self.stack.pop();
    }

    fn visit_leaf_node_enter(&mut self, node: Node<'pr>) {
        self.dispatch(&node);
        self.leaf = Some(node);
    }

    fn visit_leaf_node_leave(&mut self) {
        self.leaf = None;
    }

    fn visit_arguments_node(&mut self, node: &ArgumentsNode<'pr>) {
        self.branch(node.as_node(), |s| ruby_prism::visit_arguments_node(s, node));
    }
    fn visit_block_argument_node(&mut self, node: &BlockArgumentNode<'pr>) {
        self.branch(node.as_node(), |s| ruby_prism::visit_block_argument_node(s, node));
    }
    fn visit_block_node(&mut self, node: &BlockNode<'pr>) {
        self.branch(node.as_node(), |s| ruby_prism::visit_block_node(s, node));
    }
    fn visit_block_parameter_node(&mut self, node: &BlockParameterNode<'pr>) {
        self.leaf(node.as_node());
    }
    fn visit_call_node(&mut self, node: &CallNode<'pr>) {
        self.branch(node.as_node(), |s| ruby_prism::visit_call_node(s, node));
    }
    fn visit_constant_path_node(&mut self, node: &ConstantPathNode<'pr>) {
        self.branch(node.as_node(), |s| ruby_prism::visit_constant_path_node(s, node));
    }
    fn visit_else_node(&mut self, node: &ElseNode<'pr>) {
        self.branch(node.as_node(), |s| ruby_prism::visit_else_node(s, node));
    }
    fn visit_ensure_node(&mut self, node: &EnsureNode<'pr>) {
        self.branch(node.as_node(), |s| ruby_prism::visit_ensure_node(s, node));
    }
    fn visit_local_variable_target_node(&mut self, node: &LocalVariableTargetNode<'pr>) {
        self.leaf(node.as_node());
    }
    fn visit_parameters_node(&mut self, node: &ParametersNode<'pr>) {
        self.branch(node.as_node(), |s| ruby_prism::visit_parameters_node(s, node));
    }
    fn visit_rescue_node(&mut self, node: &RescueNode<'pr>) {
        self.branch(node.as_node(), |s| ruby_prism::visit_rescue_node(s, node));
    }
    fn visit_splat_node(&mut self, node: &SplatNode<'pr>) {
        self.branch(node.as_node(), |s| ruby_prism::visit_splat_node(s, node));
    }
    fn visit_statements_node(&mut self, node: &StatementsNode<'pr>) {
        self.branch(node.as_node(), |s| ruby_prism::visit_statements_node(s, node));
    }
}

/// Collects `Facts` (string and heredoc layout) in a separate, cheap walk.
struct FactCollector<'s, 'a> {
    src: &'s Source<'a>,
    facts: &'s mut Facts,
}

impl FactCollector<'_, '_> {
    fn cover(&mut self, start: usize, end: usize) {
        if end > start {
            for l in self.src.line_of(start)..=self.src.line_of(end - 1) {
                self.facts.string_lines[l] = true;
            }
        }
    }

    fn string_like(&mut self, start: usize, end: usize, opening: Option<&[u8]>, body: Option<(usize, usize, usize)>) {
        let Some(open) = opening else { return };
        if !open.starts_with(b"<<") {
            self.facts.string_ranges.push((start, end));
        } else if let Some((b, t, t_end)) = body {
            self.heredoc(b, t, t_end, open);
            // loc.heredoc_body starts at the beginning of the body's first line; Prism's first
            // part starts after a `<<~` indentation when it is an interpolation (`\t#{a} b`).
            self.facts.string_ranges.push((self.src.line_start(self.src.line_of(b)), t));
        }
    }

    /// Body from `body` to the terminator line starting at `term` (ending at `term_end`).
    fn heredoc(&mut self, body: usize, term: usize, term_end: usize, opening: &[u8]) {
        let delimiter = self.src.slice(term, term_end).trim().to_string();
        self.facts.heredocs.push(Heredoc {
            first: self.src.line_of(body),
            terminator: self.src.line_of(term),
            delimiter,
            quoted: opening.ends_with(b"'"),
        });
    }
}

impl<'pr> Visit<'pr> for FactCollector<'_, '_> {
    fn visit_string_node(&mut self, node: &StringNode<'pr>) {
        let c = node.content_loc();
        self.cover(c.start_offset(), c.end_offset());
        let loc = node.location();
        let body = node.closing_loc().map(|t| (c.start_offset(), t.start_offset(), t.end_offset()));
        self.string_like(loc.start_offset(), loc.end_offset(), node.opening_loc().map(|o| o.as_slice()), body);
    }

    fn visit_interpolated_string_node(&mut self, node: &InterpolatedStringNode<'pr>) {
        let loc = node.location();
        let body = match (node.parts().first(), node.closing_loc()) {
            (Some(p), Some(t)) => Some((p.location().start_offset(), t.start_offset(), t.end_offset())),
            _ => None,
        };
        self.string_like(loc.start_offset(), loc.end_offset(), node.opening_loc().map(|o| o.as_slice()), body);
        ruby_prism::visit_interpolated_string_node(self, node);
    }

    fn visit_x_string_node(&mut self, node: &XStringNode<'pr>) {
        let c = node.content_loc();
        self.cover(c.start_offset(), c.end_offset());
        if node.opening_loc().as_slice().starts_with(b"<<") {
            let t = node.closing_loc();
            self.heredoc(c.start_offset(), t.start_offset(), t.end_offset(), node.opening_loc().as_slice());
        }
    }

    fn visit_regular_expression_node(&mut self, node: &RegularExpressionNode<'pr>) {
        let c = node.content_loc();
        self.cover(c.start_offset(), c.end_offset());
    }
}

/// Ruby's Float#to_s for a version (3.4, 2.7, 4.0).
fn format_ruby_version(v: f64) -> String {
    let s = format!("{v}");
    if s.contains('.') { s } else { format!("{s}.0") }
}

/// Cop::Base#add_offense ignores a second offense on a range the cop already reported.
/// Runner's `offenses_by_iteration.flatten.uniq`: Offense equality is line, column, cop, message and
/// severity (fixed per cop), not the range, so two ranges starting at one position collapse.
fn dedup(out: &mut Vec<Offense>) {
    let mut seen = std::collections::HashSet::new();
    let keep: Vec<bool> = out.iter().map(|o| seen.insert((o.cop, o.start, o.message.as_str()))).collect();
    drop(seen);
    let mut keep = keep.into_iter();
    out.retain(|_| keep.next().unwrap());
}
