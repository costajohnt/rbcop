//! Pieces of RuboCop's ReparsedEquivalence mixin: does a correction still parse, and does the
//! corrected code parse to the same (normalized) AST. Parser-gem AST equality is approximated by a
//! structural serialization of the Prism tree (kinds, call names, leaf source), normalized like
//! RedundantParentheses#normalize_reparsed_ast: one-child parentheses unwrapped, nested statement
//! sequences spliced, `and`/`or` chains flattened.

use crate::autocorrect::corrector::Corrector;
use crate::node_kind as kind;
use crate::source::Source;
use ruby_prism::{Node, Visit};
use std::sync::Arc;

/// `correction_parses?`: the source with the edits applied (no clobbering) has no syntax errors.
pub fn correction_parses(
    source: Arc<str>,
    version: &'static str,
    legacy: Option<f64>,
    edit: impl FnOnce(&mut Corrector),
) -> bool {
    let mut c = Corrector::new(source);
    edit(&mut c);
    if c.clobbered() {
        return false;
    }
    valid_syntax(&c.rewrite(), version, legacy)
}

/// Prism parses `text` without errors, except those the parser gem accepts when it is the
/// target's parser (`retry` outside `rescue`, top-level `yield`; `Source::legacy`).
pub fn valid_syntax(text: &str, version: &'static str, legacy: Option<f64>) -> bool {
    parse_clean(text, &mut Vec::new(), version, legacy).is_some()
}

/// The parse of `text` when it has no syntax errors. With `legacy` (a target below 3.3, parsed by
/// the parser gem) the file is parsed and its Prism errors tolerated as `runner::analyze` does,
/// and the target grammar's own (`legacy_syntax`: newer syntax, `a = foo 1 or b`, ...) count.
pub fn parse_clean<'t>(
    text: &'t str,
    buf: &'t mut Vec<u8>,
    version: &'static str,
    legacy: Option<f64>,
) -> Option<ruby_prism::ParseResult<'t>> {
    let target = legacy.unwrap_or(f64::INFINITY);
    let (result, tokens, .., lexer_errors) = crate::runner::parse_for_target(text, buf, version, target);
    if !lexer_errors.is_empty() {
        return None;
    }
    // From 2.7 the parser gem's numbered-parameter errors are the runner's tree walk, not Prism's.
    // (`runner::analyze`'s `numbered_kind`); Prism's reserved-name errors stay where it has none.
    let walk = legacy.is_some_and(|t| t >= 2.7)
        && !crate::ast::deeper_than(&result.node(), crate::runner::MAX_AST_DEPTH);
    let walked = if walk { crate::syntax::numbered_parameter_errors(&result.node(), target) } else { Vec::new() };
    if !walked.is_empty() {
        return None;
    }
    let numbered = |e: &ruby_prism::Diagnostic| {
        let k = e.type_name();
        walk && (k.starts_with("numbered_parameter_") || k == "expression_not_writable_numbered")
    };
    let sclass = if legacy.is_some() { crate::syntax::accepted_offsets(&result) } else { Vec::new() };
    if result.errors().any(|e| !crate::runner::tolerated(&e, legacy.is_some(), target, text, &sclass) && !numbered(&e)) {
        return None;
    }
    if legacy.is_none() {
        return Some(result);
    }
    // The parser-gem simulation recurses over the tree (#351): a tree the runner would not inspect
    // does not count as clean.
    if crate::ast::deeper_than(&result.node(), crate::runner::MAX_AST_DEPTH) {
        return None;
    }
    let diags = crate::legacy_syntax::diagnostics(&result.node(), &tokens, text, target, None, &[], &[]).0;
    diags.is_empty().then_some(result)
}

/// The normalized structure of `node` (whose source is `text`).
pub fn serialize(text: &str, node: &Node) -> String {
    serialize_folding(text, node, false)
}

/// `serialize`, with RedundantLineBreak#fold_string_concatenation when `fold` is set: string
/// literals compare by value, adjacent literal parts merge, and `str + str` folds into one string.
pub fn serialize_folding(text: &str, node: &Node, fold: bool) -> String {
    // `__LINE__` is an `int` of its line in the parsed source: the scope fragment RuboCop reparses
    // (line 1 at the node), or the whole file.
    let line_base = if node.as_program_node().is_some() { 0 } else { node.location().start_offset() };
    let mut s = Ser {
        text,
        out: String::new(),
        frames: vec![],
        fold,
        suppress: 0,
        budget: FOLD_BUDGET,
        line_base,
        unfold: vec![],
        close: vec![],
    };
    s.visit(node);
    s.out
}

/// `parses_equivalently?`: `fragment` parses without errors to a single statement (or, with
/// `whole_file`, a program) whose structure is `original`.
pub fn parses_equivalently(
    original: &str,
    fragment: &str,
    whole_file: bool,
    version: &'static str,
    legacy: Option<f64>,
) -> bool {
    parses_equivalently_folding(original, fragment, whole_file, version, legacy, false)
}

/// `parses_equivalently` with `serialize_folding`.
pub fn parses_equivalently_folding(
    original: &str,
    fragment: &str,
    whole_file: bool,
    version: &'static str,
    legacy: Option<f64>,
    fold: bool,
) -> bool {
    // RuboCop reparses text cut from the corrected buffer source (`\r\n` already `\n`, as in
    // `Source::text`), which Parser::Source::Buffer normalizes a second time: a `\r\r\n` in the file
    // is a plain newline there (`__END__\r\r\n` becomes the data marker, #585).
    let normalized;
    let fragment = if legacy.is_some() && fragment.contains("\r\n") {
        normalized = fragment.replace("\r\n", "\n");
        normalized.as_str()
    } else {
        fragment
    };
    let mut buf = Vec::new();
    let Some(result) = parse_clean(fragment, &mut buf, version, legacy) else { return false };
    let root = result.node();
    if whole_file {
        return serialize_folding(fragment, &root, fold) == original;
    }
    let stmts: Vec<Node> = root.as_program_node().unwrap().statements().body().iter().collect();
    match stmts.as_slice() {
        [one] => serialize_folding(fragment, one, fold) == original,
        _ => false,
    }
}

/// Whether RuboCop's reparse of a binary file's scope fragment fails (#816): ProcessedSource
/// parses the fragment as UTF-8 (it lacks the magic comment), while the original's string values
/// are ASCII-8BIT. So it fails on any non-ASCII byte outside comments, any string,
/// symbol or command literal whose value is not ASCII (one a `\u` escape makes UTF-8 is equal
/// below 3.3, where the parser gem builds it as UTF-8 in both), and any regexp whose escapes are
/// not valid UTF-8 (`/\x8d/` is "invalid multibyte escape").
/// ponytail: RuboCop raises a cop error for a `:"\x88"` symbol below 3.3; this only drops the item.
fn utf8_fragment_differs(fragment: &str, version: &'static str, legacy: Option<f64>) -> bool {
    let mut buf = Vec::new();
    let Some(result) = parse_clean(fragment, &mut buf, version, legacy) else { return false };
    let bytes = fragment.as_bytes();
    let mut code = bytes.to_vec();
    for c in result.comments() {
        let l = c.location();
        code[l.start_offset()..l.end_offset()].fill(b' ');
    }
    if !code.is_ascii() {
        return true;
    }
    struct V {
        legacy: bool,
        differs: bool,
    }
    impl<'pr> Visit<'pr> for V {
        fn visit_string_node(&mut self, n: &ruby_prism::StringNode<'pr>) {
            self.differs |= !n.unescaped().is_ascii() && !(self.legacy && unicode_escape(&n.location()));
        }
        fn visit_x_string_node(&mut self, n: &ruby_prism::XStringNode<'pr>) {
            self.differs |= !n.unescaped().is_ascii() && !(self.legacy && unicode_escape(&n.location()));
        }
        fn visit_symbol_node(&mut self, n: &ruby_prism::SymbolNode<'pr>) {
            self.differs |= !n.unescaped().is_ascii() && !(self.legacy && unicode_escape(&n.location()));
        }
        fn visit_regular_expression_node(&mut self, n: &ruby_prism::RegularExpressionNode<'pr>) {
            self.differs |= !n.is_ascii_8bit() && !utf8_escapes(n.content_loc().as_slice());
        }
    }
    let mut v = V { legacy: legacy.is_some(), differs: false };
    v.visit(&result.node());
    v.differs
}

/// A `\u` escape in the literal: the parser gem builds its value as UTF-8.
fn unicode_escape(l: &ruby_prism::Location) -> bool {
    l.as_slice().windows(2).any(|w| w == b"\\u")
}

/// Whether a regexp's `\xHH` / octal escapes spell valid UTF-8 (other escapes are ASCII).
fn utf8_escapes(content: &[u8]) -> bool {
    let hex = |b: u8| (b as char).to_digit(16);
    let mut out = Vec::with_capacity(content.len());
    let mut i = 0;
    while i < content.len() {
        if content[i] != b'\\' || i + 1 == content.len() {
            out.push(content[i]);
            i += 1;
            continue;
        }
        let next = content[i + 1];
        if next == b'x' && let Some(h) = content.get(i + 2).and_then(|&b| hex(b)) {
            let mut v = h;
            i += 3;
            if let Some(l) = content.get(i).and_then(|&b| hex(b)) {
                v = v * 16 + l;
                i += 1;
            }
            out.push(v as u8);
        } else if (b'0'..=b'7').contains(&next) {
            let (mut v, mut k) = (0u32, i + 1);
            while k < content.len() && k < i + 4 && (b'0'..=b'7').contains(&content[k]) {
                v = v * 8 + (content[k] - b'0') as u32;
                k += 1;
            }
            out.push(v as u8);
            i = k;
        } else {
            out.extend_from_slice(&[b'\\', next]);
            i += 2;
        }
    }
    std::str::from_utf8(&out).is_ok()
}

#[derive(Clone, Copy, PartialEq)]
enum Frame {
    /// Emitted `(`...`)`.
    Open(usize),
    /// Unwrapped parentheses (their statements inline).
    Inline,
    /// A statements list.
    Stmts,
    /// The generic enter of a StatementsNode (a parentheses body): no output of its own.
    Pass,
    /// A string emitted folded: no output for anything below it.
    Folded,
}

/// A part of a folded string: literal bytes, or a serialized interpolation.
enum Part {
    Str(Vec<u8>),
    Other(String),
}

/// Fold steps per serialization: past this, strings stop folding (pathological `+` chains).
const FOLD_BUDGET: usize = 1_000_000;

struct Ser<'t> {
    text: &'t str,
    out: String,
    frames: Vec<Frame>,
    fold: bool,
    /// Nodes below a Folded frame produce no output.
    suppress: usize,
    budget: usize,
    /// Where line 1 of the parsed source starts in `text`.
    line_base: usize,
    /// (literal start, the unary call's opening) of a `- 1.foo` emitted as `(- 1).foo`.
    unfold: Vec<(usize, String)>,
    /// Frame depths whose leave closes an unfolded unary call too.
    close: Vec<usize>,
}

fn numeric(n: &Node) -> bool {
    matches!(n, Node::IntegerNode { .. } | Node::FloatNode { .. } | Node::RationalNode { .. } | Node::ImaginaryNode { .. })
}

/// Below 3.3 the parser gem lexes `- 1` as one negative literal before any method call binds:
/// `- 1.foo` is `(send (int -1) :foo)` where Prism has `-@` on `1.foo` (#637), and only a binary
/// `**` directly on the literal keeps the unary call outside (`- 1 ** 2`). Returns the start of the
/// leftmost literal the unary call moves onto.
fn unfolded_unary(node: &Node) -> Option<usize> {
    let call = node.as_call_node()?;
    let op = call.name().as_slice();
    if !crate::helpers::literal_node::parser_gem_file()
        || !(op == b"-@" || op == b"+@")
        || call.call_operator_loc().is_some()
        || call.arguments().is_some()
        || call.block().is_some()
    {
        return None;
    }
    let mut n = call.receiver()?;
    if numeric(&n) || call.message_loc().is_none_or(|m| m.end_offset() > n.location().start_offset()) {
        return None;
    }
    while let Some(c) = n.as_call_node() {
        let recv = c.receiver()?;
        if numeric(&recv) && c.name().as_slice() == b"**" && c.call_operator_loc().is_none() {
            return None;
        }
        n = recv;
    }
    numeric(&n).then(|| n.location().start_offset())
}

impl Ser<'_> {
    /// RedundantLineBreak#fold_string_concatenation of a node, when it folds to a str/dstr.
    fn folded(&mut self, node: &Node) -> Option<Vec<Part>> {
        let candidate = match node {
            Node::StringNode { .. } | Node::InterpolatedStringNode { .. } => true,
            Node::CallNode { .. } => node.as_call_node().unwrap().name().as_slice() == b"+",
            _ => false,
        };
        if !candidate {
            return None;
        }
        self.budget = self.budget.checked_sub(1)?;
        let parts: Vec<Part> = match node {
            Node::StringNode { .. } => return Some(vec![Part::Str(node.as_string_node().unwrap().unescaped().to_vec())]),
            Node::InterpolatedStringNode { .. } => {
                let mut out = vec![];
                for p in node.as_interpolated_string_node().unwrap().parts().iter() {
                    match self.folded(&p) {
                        Some(ps) => out.extend(ps),
                        None => {
                            let mut sub = Ser {
                                text: self.text,
                                out: String::new(),
                                frames: vec![],
                                fold: true,
                                suppress: 0,
                                budget: self.budget,
                                line_base: self.line_base,
                                unfold: vec![],
                                close: vec![],
                            };
                            sub.visit(&p);
                            self.budget = sub.budget;
                            out.push(Part::Other(sub.out));
                        }
                    }
                }
                out
            }
            Node::CallNode { .. } => {
                let c = node.as_call_node().unwrap();
                if c.name().as_slice() != b"+" || crate::ast::is_csend(&c) || c.block().is_some() {
                    return None;
                }
                let mut out = self.folded(&c.receiver()?)?;
                for a in crate::ast::call_args(&c) {
                    out.extend(self.folded(&a)?);
                }
                out
            }
            _ => return None,
        };
        // merge_string_parts: adjacent literal parts join.
        let mut merged: Vec<Part> = vec![];
        for p in parts {
            match (merged.last_mut(), p) {
                (Some(Part::Str(a)), Part::Str(b)) => a.extend(b),
                (_, p) => merged.push(p),
            }
        }
        Some(merged)
    }

    fn emit_folded(&mut self, parts: &[Part]) {
        let str_of = |b: &[u8]| format!("[str {:?}]", String::from_utf8_lossy(b));
        if let [Part::Str(b)] = parts {
            self.out.push_str(&str_of(b));
            return;
        }
        self.out.push_str("(dstr");
        for p in parts {
            match p {
                Part::Str(b) => self.out.push_str(&str_of(b)),
                Part::Other(s) => self.out.push_str(s),
            }
        }
        self.out.push(')');
    }

    /// Emits the opening of the unary call `unfolded_unary` moved onto this literal.
    fn open_unfolded(&mut self, node: &Node) -> bool {
        if self.unfold.is_empty() || !numeric(node) {
            return false;
        }
        let at = node.location().start_offset();
        let Some(i) = self.unfold.iter().rposition(|u| u.0 == at) else { return false };
        let (_, open) = self.unfold.remove(i);
        self.out.push_str(&open);
        true
    }

    fn last(&self) -> Option<Frame> {
        self.frames.iter().rev().find(|f| **f != Frame::Pass).copied()
    }

    /// Kind of the nearest emitted frame (statement lists and unwrapped parentheses skipped).
    fn emitted_parent(&self) -> Option<usize> {
        self.frames.iter().rev().find_map(|f| match f {
            Frame::Open(k) => Some(*k),
            _ => None,
        })
    }
}

/// Parentheses that hold several statements, their own or those of the parentheses that are their
/// only statement: `((a; b))` normalizes to `(a; b)`.
fn is_sequence(p: &ruby_prism::ParenthesesNode) -> bool {
    let Some(s) = p.body().and_then(|b| b.as_statements_node()) else { return false };
    s.body().len() > 1
        || s.body().iter().next().and_then(|n| n.as_parentheses_node()).is_some_and(|inner| is_sequence(&inner))
}

impl<'pr> Visit<'pr> for Ser<'_> {
    fn visit_branch_node_enter(&mut self, node: Node<'pr>) {
        if self.suppress > 0 {
            return self.frames.push(Frame::Pass);
        }
        if let Some(at) = unfolded_unary(&node) {
            let c = node.as_call_node().unwrap();
            let name = std::str::from_utf8(c.name().as_slice()).unwrap_or("");
            self.unfold.push((at, format!("({} {name}r", kind::of(&node))));
            return self.frames.push(Frame::Pass);
        }
        if self.open_unfolded(&node) {
            self.close.push(self.frames.len());
        }
        if self.fold
            && matches!(node, Node::InterpolatedStringNode { .. } | Node::CallNode { .. })
            && let Some(parts) = self.folded(&node)
        {
            self.emit_folded(&parts);
            self.suppress += 1;
            return self.frames.push(Frame::Folded);
        }
        let k = kind::of(&node);
        let frame = match &node {
            Node::StatementsNode { .. } => Frame::Pass,
            Node::ParenthesesNode { .. } => {
                let p = node.as_parentheses_node().unwrap();
                // One statement is unwrapped, and a sequence spliced into an enclosing one.
                if p.body().is_none() || (is_sequence(&p) && self.last() != Some(Frame::Stmts)) {
                    Frame::Open(k)
                } else {
                    Frame::Inline
                }
            }
            Node::AndNode { .. } | Node::OrNode { .. } if self.emitted_parent() == Some(k) => Frame::Inline,
            _ => Frame::Open(k),
        };
        if let Frame::Open(k) = frame {
            self.out.push('(');
            self.out.push_str(&k.to_string());
            if let Some(c) = node.as_call_node() {
                self.out.push(' ');
                // The method name, as in parser's `send`: an index call's message_loc spans its
                // arguments (`[("a")]`), and `foo.()` is `foo.call`.
                self.out.push_str(std::str::from_utf8(c.name().as_slice()).unwrap_or(""));
                self.out.push(if c.receiver().is_some() { 'r' } else { '-' });
                self.out
                    .push_str(c.call_operator_loc().map_or("", |m| std::str::from_utf8(m.as_slice()).unwrap_or("")));
            }
            if matches!(node, Node::PinnedExpressionNode { .. }) {
                // `^(a)` is parser `(pin (begin (lvar)))`, which normalizes to `^a`.
                self.out.truncate(self.out.len() - k.to_string().len());
                self.out.push_str(&kind::PINNED_VARIABLE_NODE.to_string());
            }
        }
        self.frames.push(frame);
    }

    fn visit_branch_node_leave(&mut self) {
        match self.frames.pop() {
            Some(Frame::Open(_)) => self.out.push(')'),
            Some(Frame::Folded) => self.suppress -= 1,
            _ => {}
        }
        if self.close.last() == Some(&self.frames.len()) {
            self.close.pop();
            self.out.push(')');
        }
    }

    fn visit_leaf_node_enter(&mut self, node: Node<'pr>) {
        if self.suppress > 0 {
            return;
        }
        if self.fold
            && let Some(parts) = self.folded(&node)
        {
            return self.emit_folded(&parts);
        }
        // Implied by the `_1` reads; below 2.7 the parsed file has none (runner drops them).
        if matches!(node, Node::NumberedParametersNode { .. }) {
            return;
        }
        let unfolded = self.open_unfolded(&node);
        let loc = node.location();
        let line;
        let k = match &node {
            // RedundantLineBreak (the folding cop) rewrites it to `__LINE0__` on both sides first.
            Node::SourceLineNode { .. } if self.fold => "__LINE__",
            Node::SourceLineNode { .. } => {
                let n = self.text.get(self.line_base..loc.start_offset()).map_or(0, |t| t.matches('\n').count());
                line = format!("__LINE__ {}", n + 1);
                &line
            }
            // It spans the whole block.
            Node::ItParametersNode { .. } => "",
            _ => &self.text[loc.start_offset()..loc.end_offset()],
        };
        self.out.push('[');
        self.out.push_str(&kind::of(&node).to_string());
        self.out.push(' ');
        self.out.push_str(k);
        self.out.push(']');
        if unfolded {
            self.out.push(')');
        }
    }

    fn visit_statements_node(&mut self, node: &ruby_prism::StatementsNode<'pr>) {
        let inline = self.suppress > 0 || self.last() == Some(Frame::Inline);
        if !inline {
            self.out.push('{');
        }
        self.frames.push(Frame::Stmts);
        ruby_prism::visit_statements_node(self, node);
        self.frames.pop();
        if !inline {
            self.out.push('}');
        }
    }
}

/// Every def/class/module/sclass, in pre-order (`reparse_scope` candidates).
#[derive(Default)]
struct Scopes<'pr>(Vec<Node<'pr>>);

impl<'pr> Visit<'pr> for Scopes<'pr> {
    fn visit_branch_node_enter(&mut self, node: Node<'pr>) {
        if matches!(
            node,
            Node::DefNode { .. } | Node::ClassNode { .. } | Node::ModuleNode { .. } | Node::SingletonClassNode { .. }
        ) {
            self.0.push(node);
        }
    }
}

/// ReparsedEquivalence#verified_subset (1.92): the whole group if it verifies with one reparse,
/// else each half bisected the same way, down to single items. Appends the verified items in order.
fn verified_subset<T: Copy>(group: &[T], verify: &dyn Fn(&[T]) -> bool, out: &mut Vec<T>) {
    if verify(group) {
        out.extend_from_slice(group);
    } else if group.len() > 1 {
        let (a, b) = group.split_at(group.len() / 2);
        verified_subset(a, verify, out);
        verified_subset(b, verify, out);
    }
}

/// (scope range, normalized original, items).
type Group<T> = (Option<(usize, usize)>, String, Vec<T>);

/// `verified_by_reparse(items, oversized: :verify)` with `apply_reparse_correction` as `apply`:
/// items grouped by reparse scope, a group kept whole when all its corrections together parse
/// equivalently, else bisected (`verified_subset`). `range` gives an item's range; returns the verified items.
pub fn verified_by_reparse<T: Copy>(
    src: &Source,
    program: &Node,
    items: &[T],
    range: impl Fn(T) -> (usize, usize),
    apply: impl Fn(&mut Corrector, T),
) -> Vec<T> {
    verified_by_reparse_folding(src, program, items, range, apply, false)
}

/// `verified_by_reparse` comparing with `serialize_folding(.., fold)` (RedundantLineBreak's
/// `normalize_reparsed_ast`).
pub fn verified_by_reparse_folding<T: Copy>(
    src: &Source,
    program: &Node,
    items: &[T],
    range: impl Fn(T) -> (usize, usize),
    apply: impl Fn(&mut Corrector, T),
    fold: bool,
) -> Vec<T> {
    let opts = ReparseOpts { fold, report_oversized: false, raw_text: src.raw_text, binary: src.binary };
    verified_by_reparse_opts(src.text, src.version, src.legacy(), program, items, range, apply, opts)
}

/// `corrected_scope_fragment`: `corrected[begin_pos...(end_pos + delta)]` in characters, where
/// RuboCop's delta is against the raw source, so each CRLF the normalised text lacks moves the
/// cut one character left (a negative end counts from the end, as Ruby's String#[] does).
/// `end` is the scope's end byte in `corrected`; `None` when Ruby's slice is nil or empty.
fn scope_fragment(corrected: &str, start: usize, end: usize, crlf: usize) -> Option<&str> {
    if crlf == 0 {
        return corrected.get(start..end);
    }
    let len = corrected.chars().count() as isize;
    let b = corrected.get(..start)?.chars().count() as isize;
    let mut x = corrected.get(..end)?.chars().count() as isize - crlf as isize;
    if x < 0 {
        x += len;
    }
    if x <= b {
        return None;
    }
    let byte = |c: isize| corrected.char_indices().nth(c as usize).map_or(corrected.len(), |(i, _)| i);
    Some(&corrected[start..byte(x.min(len))])
}

/// `verified_by_reparse(items, oversized:)`: with `report_oversized` (`oversized: :report`, the
/// default), a group whose scope (or the raw file) exceeds 64 KiB is kept without reparsing.
pub fn verified_by_reparse_with<T: Copy>(
    src: &Source,
    program: &Node,
    items: &[T],
    range: impl Fn(T) -> (usize, usize),
    apply: impl Fn(&mut Corrector, T),
    report_oversized: bool,
) -> Vec<T> {
    let opts = ReparseOpts { fold: false, report_oversized, raw_text: src.raw_text, binary: src.binary };
    verified_by_reparse_opts(src.text, src.version, src.legacy(), program, items, range, apply, opts)
}

/// MAX_VERIFICATION_FRAGMENT_SIZE (characters of the reparse scope).
const MAX_VERIFICATION_FRAGMENT_SIZE: usize = 64 * 1024;

/// Bound on item-by-item re-verification of a failed group: items x file bytes rewritten.
const MAX_ITEM_BY_ITEM_WORK: usize = 1 << 30;

#[derive(Clone, Copy)]
struct ReparseOpts<'a> {
    fold: bool,
    report_oversized: bool,
    /// `processed_source.raw_source` (CRLF intact): the whole-file size for `report_oversized`.
    raw_text: &'a str,
    /// The file is binary (ASCII-8BIT) by its magic comment (`Source::binary`).
    binary: bool,
}

#[allow(clippy::too_many_arguments)]
fn verified_by_reparse_opts<T: Copy>(
    text: &str,
    version: &'static str,
    legacy: Option<f64>,
    program: &Node,
    items: &[T],
    range: impl Fn(T) -> (usize, usize),
    apply: impl Fn(&mut Corrector, T),
    opts: ReparseOpts,
) -> Vec<T> {
    let ReparseOpts { fold, report_oversized, raw_text, binary } = opts;
    let crlf = if raw_text.len() == text.len() { 0 } else { raw_text.matches("\r\n").count() };
    let source: Arc<str> = Arc::from(text);
    // (scope range, normalized original, items) in order of first appearance.
    let mut groups: Vec<Group<T>> = vec![];
    let mut scopes = Scopes::default();
    if !items.is_empty() {
        scopes.visit(program);
    }
    for &item in items {
        // `reparse_scope`: the innermost (last in pre-order) scope containing the range.
        let r = range(item);
        let found = scopes.0.iter().rev().find(|n| {
            let loc = n.location();
            loc.start_offset() <= r.0 && r.1 <= loc.end_offset()
        });
        let scope = found.map(|n| (n.location().start_offset(), n.location().end_offset()));
        match groups.iter_mut().find(|g| g.0 == scope) {
            Some(g) => g.2.push(item),
            None => {
                let original = serialize_folding(text, found.unwrap_or(program), fold);
                groups.push((scope, original, vec![item]));
            }
        }
    }
    let verify = |group: &[T], scope: Option<(usize, usize)>, original: &str| {
        let mut c = Corrector::new(source.clone());
        for &item in group {
            apply(&mut c, item);
        }
        if c.clobbered() {
            return false;
        }
        let corrected = c.rewrite();
        match scope {
            Some((s, e)) => {
                let end = (e as isize + corrected.len() as isize - text.len() as isize) as usize;
                scope_fragment(&corrected, s, end, crlf).is_some_and(|fragment| {
                    !(binary && utf8_fragment_differs(fragment, version, legacy))
                        && parses_equivalently_folding(original, fragment, false, version, legacy, fold)
                })
            }
            None => parses_equivalently_folding(original, &corrected, true, version, legacy, fold),
        }
    };
    let mut out = vec![];
    for (scope, original, group) in &groups {
        let too_large = || {
            let fragment = scope.map_or(raw_text, |(s, e)| &text[s..e]);
            fragment.chars().count() > MAX_VERIFICATION_FRAGMENT_SIZE
        };
        if report_oversized && too_large() {
            out.extend(group.iter().copied());
        } else if group.len().saturating_mul(text.len()) <= MAX_ITEM_BY_ITEM_WORK {
            verified_subset(group, &|g: &[T]| verify(g, *scope, original), &mut out);
        } else if verify(group, *scope, original) {
            out.extend(group.iter().copied());
        }
        // ponytail: past MAX_ITEM_BY_ITEM_WORK a failed group reports nothing (RuboCop would
        // bisect it); deliberate bound for untrusted input.
    }
    out
}

#[cfg(test)]
mod tests {
    use super::verified_subset;
    use std::cell::Cell;

    #[test]
    fn verified_subset_bisects() {
        // A group verifies when it holds no 3 and not both 1 and 2 (they interact).
        let calls = Cell::new(0);
        let ok = |g: &[i32]| {
            calls.set(calls.get() + 1);
            !g.contains(&3) && !(g.contains(&1) && g.contains(&2))
        };
        let mut out = vec![];
        verified_subset(&[0, 1, 2, 3, 4, 5, 6, 7], &ok, &mut out);
        // [0..8] fails; [0,1,2,3] fails; [0,1] ok; [2,3] fails; [2] ok; [3] fails; [4..8] ok.
        assert_eq!(out, [0, 1, 2, 4, 5, 6, 7]);
        assert_eq!(calls.get(), 7);
    }
}
