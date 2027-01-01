//! What rubocop-i18n's cops share: GetText's and RailsI18n's decorators, the sentence search of the
//! two DecorateString cops, and the string search of the formatting cops.

use crate::config::value::RubyRegex;
use crate::helpers::parser_parent::parser_parent_index;
use crate::helpers::parser_sexp::{line_spans, line_values, quoting};
use crate::prelude::*;
use ruby_prism::{CallNode, NodeList, Visit};

/// `GetText.supported_decorators`
pub const GETTEXT_DECORATORS: &[&str] = &[
    "_", "n_", "np_", "ns_", "N_", "Nn_", "D_", "Dn_", "Ds_", "Dns_", "d_", "dn_", "ds_", "dns_", "p_", "s_",
];
/// The method names whose selector is one of those: the cops compare `loc.selector.source`, which
/// for a setter call (`a._ = 1`) has no `=`.
pub const GETTEXT_NAMES: &[&str] = &[
    "_", "n_", "np_", "ns_", "N_", "Nn_", "D_", "Dn_", "Ds_", "Dns_", "d_", "dn_", "ds_", "dns_", "p_", "s_", "_=",
    "n_=", "np_=", "ns_=", "N_=", "Nn_=", "D_=", "Dn_=", "Ds_=", "Dns_=", "d_=", "dn_=", "ds_=", "dns_=", "p_=", "s_=",
];

/// `RailsI18n.supported_decorators`
pub const RAILS_DECORATORS: &[&str] = &["t", "t!", "translate", "translate!"];
pub const RAILS_NAMES: &[&str] = &["t", "t!", "translate", "translate!", "t=", "translate="];

/// `node.loc.selector.source` of a call; None for `foo.()`, which has no selector.
pub fn selector<'pr>(call: &CallNode<'pr>) -> Option<&'pr str> {
    call.message_loc().map(|l| text(&l)).filter(|s| !s.starts_with('('))
}

/// A parser `str` node's value: a string literal that is not a `dstr`, or `__FILE__`.
fn str_value(cx: &Cx, node: &Node) -> Option<Vec<u8>> {
    match node {
        Node::SourceFileNode { .. } => Some(cx.src.absolute_path().into_bytes()),
        Node::StringNode { .. } if !is_parser_dstr(node) => Some(node.as_string_node()?.unescaped().to_vec()),
        _ => glued_heredoc(node),
    }
}

/// `str_type?`
pub fn is_str(node: &Node) -> bool {
    node.as_source_file_node().is_some()
        || (node.as_string_node().is_some() && !is_parser_dstr(node))
        || glued_heredoc(node).is_some()
}

/// A squiggly heredoc whose lines all end in a backslash is one `str` in parser, several parts in Prism.
fn glued_heredoc(node: &Node) -> Option<Vec<u8>> {
    node.as_interpolated_string_node().filter(|_| is_heredoc(node))?;
    match <[Child; 1]>::try_from(children(node)) {
        Ok([Child::Str { value, .. }]) => Some(value),
        _ => None,
    }
}

/// A child of a parser `dstr`, `xstr` or `dsym`.
enum Child<'pr> {
    Str { start: usize, end: usize, value: Vec<u8> },
    Node(Node<'pr>),
}

/// Parser's `str` nodes for `content` (at `start` in the source): one per line.
fn lines<'pr>(start: usize, content: &[u8], value: &[u8], opening: &[u8]) -> Vec<Child<'pr>> {
    let (interp, delims) = quoting(opening);
    let spans = line_spans(content, interp);
    let values: Vec<Vec<u8>> = match line_values(content, value, interp, &delims) {
        Some(v) => v.into_iter().map(<[u8]>::to_vec).collect(),
        // ponytail: an escape `line_values` does not size leaves the lines as written
        None => spans.iter().map(|&(s, e)| content[s..e].to_vec()).collect(),
    };
    spans
        .into_iter()
        .zip(values)
        .map(|((s, e), value)| Child::Str { start: start + s, end: start + e, value })
        .collect()
}

fn part_children<'pr>(parts: NodeList<'pr>, opening: &[u8]) -> Vec<Child<'pr>> {
    let mut out: Vec<Child> = Vec::new();
    for p in parts.iter() {
        let Some(s) = p.as_string_node().filter(|s| s.opening_loc().is_none()) else {
            out.push(Child::Node(p));
            continue;
        };
        let content = s.content_loc();
        for c in lines(content.start_offset(), content.as_slice(), s.unescaped(), opening) {
            // A heredoc line that ends in a backslash-newline goes on in Prism's next part.
            if opening.starts_with(b"<<")
                && let Some(Child::Str { end, value, .. }) = out.last_mut()
                && !value.ends_with(b"\n")
                && let Child::Str { end: e, value: v, .. } = &c
            {
                *end = *e;
                value.extend(v);
                continue;
            }
            out.push(c);
        }
    }
    out
}

/// The children of a literal that parser makes a `dstr`, `xstr`, `dsym` or `regexp`.
fn children<'pr>(node: &Node<'pr>) -> Vec<Child<'pr>> {
    let of = |o: Option<ruby_prism::Location<'pr>>| o.map(|o| o.as_slice()).unwrap_or_default();
    // A regexp's strings are its source text.
    let regexp = |c: ruby_prism::Location<'pr>, o: ruby_prism::Location<'pr>| {
        lines(c.start_offset(), c.as_slice(), c.as_slice(), o.as_slice())
    };
    if let Some(r) = node.as_regular_expression_node() {
        return regexp(r.content_loc(), r.opening_loc());
    }
    if let Some(r) = node.as_match_last_line_node() {
        return regexp(r.content_loc(), r.opening_loc());
    }
    if let Some(r) = node.as_interpolated_regular_expression_node() {
        return part_children(r.parts(), r.opening_loc().as_slice());
    }
    if let Some(r) = node.as_interpolated_match_last_line_node() {
        return part_children(r.parts(), r.opening_loc().as_slice());
    }
    if let Some(s) = node.as_string_node() {
        let c = s.content_loc();
        return lines(c.start_offset(), c.as_slice(), s.unescaped(), of(s.opening_loc()));
    }
    if let Some(s) = node.as_interpolated_string_node() {
        return part_children(s.parts(), of(s.opening_loc()));
    }
    if let Some(x) = node.as_x_string_node() {
        let c = x.content_loc();
        return lines(c.start_offset(), c.as_slice(), x.unescaped(), x.opening_loc().as_slice());
    }
    if let Some(x) = node.as_interpolated_x_string_node() {
        return part_children(x.parts(), x.opening_loc().as_slice());
    }
    if let Some(s) = node.as_symbol_node() {
        let Some(c) = s.value_loc() else { return Vec::new() };
        return lines(c.start_offset(), c.as_slice(), s.unescaped(), of(s.opening_loc()));
    }
    node.as_interpolated_symbol_node().map_or_else(Vec::new, |s| part_children(s.parts(), of(s.opening_loc())))
}

/// The regexp a DecorateString cop tests a string with.
pub enum Sentence {
    Fixed(&'static Regex),
    Config(RubyRegex),
    /// `Regexp.new` raises on the setting, each time a string is tested.
    Invalid,
}

/// What Unicode 17 (Ruby 4.0) added to `[[:upper:]]`, `[[:lower:]]`, `[[:alpha:]]` and `[[:digit:]]`:
/// the regex crate's tables are Unicode 16's. Empty once it has these.
const UPPER_17: &str = r"\u{A7CE}\u{A7D2}\u{A7D4}\u{16EA0}-\u{16EB8}";
const LOWER_17: &str = r"\u{A7CF}\u{A7F1}\u{16EBB}-\u{16ED3}";
const ALPHA_17: &str = concat!(
    r"\u{88F}\u{C5C}\u{CDC}\u{A7CE}-\u{A7CF}\u{A7D2}\u{A7D4}\u{A7F1}\u{10940}-\u{10959}\u{10EC5}-\u{10EC7}",
    r"\u{10EFA}-\u{10EFB}\u{11B60}-\u{11B67}\u{11DB0}-\u{11DDB}\u{16EA0}-\u{16EB8}\u{16EBB}-\u{16ED3}",
    r"\u{16FF2}-\u{16FF6}\u{187F8}-\u{187FF}\u{18D09}-\u{18D1E}\u{18D80}-\u{18DF2}\u{1E6C0}-\u{1E6DE}",
    r"\u{1E6E0}-\u{1E6F5}\u{1E6FE}-\u{1E6FF}\u{2B73A}-\u{2B73F}\u{2CEA2}-\u{2CEAD}\u{323B0}-\u{33479}"
);
const DIGIT_17: &str = r"\u{11DE0}-\u{11DE9}";

/// Ruby's POSIX brackets are Unicode ones, the regex crate's ASCII.
pub fn posix_classes(src: &str) -> String {
    src.replace("[:upper:]", &[r"\p{Uppercase}", UPPER_17].concat())
        .replace("[:lower:]", &[r"\p{Lowercase}", LOWER_17].concat())
        .replace("[:alpha:]", &[r"\p{Alphabetic}", ALPHA_17].concat())
        .replace("[:digit:]", &[r"\p{Nd}", DIGIT_17].concat())
        .replace("[:alnum:]", &[r"\p{Alphabetic}\p{Nd}", ALPHA_17, DIGIT_17].concat())
        .replace("[:blank:]", r"\p{Zs}\t")
        .replace("[:space:]", r"\p{White_Space}")
}

/// `/^\s*[[:upper:]][[:alpha:]]*[[:blank:]]+.*[.!?]$/`
pub static SENTENCE: LazyLock<Regex> = LazyLock::new(|| gem_regex(r"^\s*[[:upper:]][[:alpha:]]*[[:blank:]]+.*[.!?]$"));

pub fn gem_regex(src: &str) -> Regex {
    Regex::new(&format!("(?m){}", helpers::ruby_string::ruby_regex_classes(&posix_classes(src)))).unwrap()
}

/// `child.valid_encoding? && child.encode(Encoding::UTF_8).chomp =~ regexp`. Err: it raises, on a
/// binary file's string with bytes above 127 (for the parser gem one with `\u` is UTF-8 even there).
fn matches(cx: &Cx, value: &[u8], source: &[u8], re: &Sentence) -> Result<bool, ()> {
    let utf8 = |s: &[u8]| cx.src.parser_gem && s.windows(2).any(|w| w == b"\\u");
    if cx.src.binary && !value.is_ascii() && !utf8(source) {
        return Err(());
    }
    let Ok(s) = std::str::from_utf8(value) else { return Ok(false) };
    let s = s.strip_suffix("\r\n").or_else(|| s.strip_suffix(['\n', '\r'])).unwrap_or(s);
    Ok(match re {
        Sentence::Fixed(r) => r.is_match(s),
        Sentence::Config(r) => r.is_match(s),
        Sentence::Invalid => return Err(()),
    })
}

/// Whether `matches` can raise in this file.
fn can_raise(cx: &Cx, re: &Sentence) -> bool {
    cx.src.binary || matches!(re, Sentence::Invalid)
}

/// `sentence?(child)` for a child of a `dstr`: a `str`, or a node whose first child is one.
fn child_is_sentence(cx: &Cx, child: &Child, re: &Sentence) -> Result<bool, ()> {
    let source = cx.src.text.as_bytes();
    let node = match child {
        Child::Str { start, end, value } => return matches(cx, value, &source[*start..*end], re),
        Child::Node(n) => n,
    };
    if let Some(e) = node.as_embedded_statements_node() {
        let first = e.statements().and_then(|s| s.body().iter().next());
        return match first.and_then(|f| str_value(cx, &f).map(|v| (f, v))) {
            Some((f, v)) => matches(cx, &v, f.location().as_slice(), re),
            None => Ok(false),
        };
    }
    if let Some(v) = str_value(cx, node) {
        return matches(cx, &v, node.location().as_slice(), re);
    }
    match children(node).first() {
        Some(Child::Str { start, end, value }) => matches(cx, value, &source[*start..*end], re),
        _ => Ok(false),
    }
}

/// A string that reads like a sentence, for `check_for_parent_decorator`.
pub struct Found {
    pub start: usize,
    pub end: usize,
    /// `node.str_type?`
    pub is_str: bool,
    /// It is a piece of an `xstr` or `dsym`: its parent is that literal.
    pub piece: bool,
}

/// The Prism nodes `on_str` / `on_dstr` nodes come from.
pub const STRING_KINDS: &[usize] = &[
    kind::STRING_NODE,
    kind::INTERPOLATED_STRING_NODE,
    kind::SOURCE_FILE_NODE,
    kind::X_STRING_NODE,
    kind::INTERPOLATED_X_STRING_NODE,
    kind::SYMBOL_NODE,
    kind::INTERPOLATED_SYMBOL_NODE,
    kind::REGULAR_EXPRESSION_NODE,
    kind::INTERPOLATED_REGULAR_EXPRESSION_NODE,
    kind::MATCH_LAST_LINE_NODE,
    kind::INTERPOLATED_MATCH_LAST_LINE_NODE,
];

/// `on_str` and `on_dstr` up to `check_for_parent_decorator`. A raise is the cop's error, and that
/// string's only.
pub fn sentences(cx: &Cx, node: &Node, re: &Sentence) -> Vec<Found> {
    let l = node.location();
    let whole = |is_str| Found { start: l.start_offset(), end: l.end_offset(), is_str, piece: false };
    let raised = |at: usize| crate::runner::cop_error(cx.cop, cx.src, at);
    let in_dstr = cx.parent().is_some_and(|p| p.as_interpolated_string_node().is_some());
    // A piece of an interpolated literal is that literal's child, seen with it.
    let piece = node.as_string_node().is_some_and(|s| s.opening_loc().is_none())
        && cx.parent().is_some_and(|p| {
            in_dstr
                || matches!(
                    kind::of(p),
                    kind::INTERPOLATED_X_STRING_NODE
                        | kind::INTERPOLATED_SYMBOL_NODE
                        | kind::INTERPOLATED_REGULAR_EXPRESSION_NODE
                        | kind::INTERPOLATED_MATCH_LAST_LINE_NODE
                )
        });
    if piece {
        return Vec::new();
    }
    if let Some(v) = str_value(cx, node) {
        return match matches(cx, &v, l.as_slice(), re) {
            Ok(true) if !in_dstr => vec![whole(true)],
            Ok(_) => Vec::new(),
            Err(()) => {
                raised(l.start_offset());
                Vec::new()
            }
        };
    }
    if node.as_symbol_node().is_some() && !is_parser_dsym(node, cx.src.target_ruby) {
        return Vec::new();
    }
    let mut out = Vec::new();
    let dstr = matches!(kind::of(node), kind::STRING_NODE | kind::INTERPOLATED_STRING_NODE);
    let reported = matches!(
        kind::of(node),
        kind::X_STRING_NODE | kind::INTERPOLATED_X_STRING_NODE | kind::SYMBOL_NODE | kind::INTERPOLATED_SYMBOL_NODE
    );
    // The pieces of a dstr or regexp are tested before `on_str` looks at their parent, so all that
    // shows of it is a raise.
    if !dstr && !reported && !can_raise(cx, re) {
        return out;
    }
    let children = children(node);
    if dstr {
        let mut found = Ok(false);
        for c in &children {
            found = child_is_sentence(cx, c, re);
            if found != Ok(false) {
                break;
            }
        }
        match found {
            Ok(true) => out.push(whole(false)),
            Ok(false) => {}
            Err(()) => raised(l.start_offset()),
        }
        if !can_raise(cx, re) {
            return out;
        }
    }
    for c in children {
        let Child::Str { start, end, value } = c else { continue };
        match matches(cx, &value, &cx.src.text.as_bytes()[start..end], re) {
            Ok(true) if reported => out.push(Found { start, end, is_str: true, piece: true }),
            Ok(_) => {}
            Err(()) => raised(start),
        }
    }
    out
}

/// A parser node with a `method_name`, as the parent of a string.
pub struct Method {
    pub name: String,
    /// `send_type?`
    pub send: bool,
    /// `loc.selector.source` of a send
    pub selector: Option<String>,
    /// The receiver is the bare `I18n` (`receiver.children == [nil, :I18n]`, also `I18n()`), or there is none.
    pub i18n_or_no_receiver: bool,
}

fn is_i18n(node: &Node) -> bool {
    if let Some(c) = node.as_call_node() {
        return c.receiver().is_none() && method_name(&c) == "I18n" && send_args(&c).is_empty() && c.block().is_none();
    }
    node.as_constant_read_node().is_some_and(|c| c.name().as_slice() == b"I18n")
}

fn call_method(call: &CallNode, send: bool) -> Method {
    Method {
        name: method_name(call).to_string(),
        send,
        selector: selector(call).map(str::to_string),
        i18n_or_no_receiver: call.receiver().is_none_or(|r| is_i18n(&r)),
    }
}

/// The parser node `ancestors[i]` (a parser parent, whose Prism child is `child`) as a method
/// call or definition; None for a node without a `method_name`, and for `super`, `yield`,
/// `defined?` and `->`, whose names no caller asks about.
fn method_at(ancestors: &[Node], i: usize, child: Option<&Node>) -> Option<Method> {
    let node = &ancestors[i];
    let named = |name: &str| Method { name: name.to_string(), send: false, selector: None, i18n_or_no_receiver: false };
    match node {
        Node::CallNode { .. } => {
            let c = node.as_call_node()?;
            (!is_match_with_lvasgn(&c)).then(|| call_method(&c, !is_csend(&c)))
        }
        Node::BlockNode { .. } => ancestors[i.checked_sub(1)?].as_call_node().map(|c| named(method_name(&c))),
        Node::DefNode { .. } => {
            Some(named(std::str::from_utf8(node.as_def_node()?.name().as_slice()).unwrap_or_default()))
        }
        // `a["x"] += 1`: the `(send a :[] (str "x"))` inside the op-asgn.
        Node::IndexOperatorWriteNode { .. } | Node::IndexOrWriteNode { .. } | Node::IndexAndWriteNode { .. } => {
            let value = match node {
                Node::IndexOperatorWriteNode { .. } => node.as_index_operator_write_node()?.value(),
                Node::IndexOrWriteNode { .. } => node.as_index_or_write_node()?.value(),
                _ => node.as_index_and_write_node()?.value(),
            };
            let in_value = child.is_some_and(|c| c.location().start_offset() >= value.location().start_offset());
            (!in_value).then(|| Method { send: true, selector: Some("[]".to_string()), ..named("[]") })
        }
        // `"x".a += 1`: the `(send (str "x") :a)`.
        _ => {
            let w = written_call(node)?;
            let (r, c) = (w.receiver?.location(), child?.location());
            let selector = text(&w.selector?).to_string();
            (r.start_offset() == c.start_offset() && r.end_offset() == c.end_offset()).then(|| Method {
                send: !w.csend,
                selector: Some(selector.clone()),
                ..named(&selector)
            })
        }
    }
}

/// `node.parent` as a method call or definition, for the visited node.
pub fn parent_method(cx: &Cx, node: &Node) -> Option<Method> {
    let i = parser_parent_index(cx.ancestors, cx.ancestors.len())?;
    method_at(cx.ancestors, i, Some(cx.ancestors.get(i + 1).unwrap_or(node)))
}

/// `ignoring_raised_parent?(node.parent)`: the parent is `raise` / `fail`, through any `new`.
pub fn raised(cx: &Cx, node: &Node) -> bool {
    let mut at = cx.ancestors.len();
    while let Some(i) = parser_parent_index(cx.ancestors, at) {
        match method_at(cx.ancestors, i, Some(cx.ancestors.get(i + 1).unwrap_or(node))) {
            Some(m) if m.name == "raise" || m.name == "fail" => return true,
            Some(m) if m.name == "new" => at = i,
            _ => return false,
        }
    }
    false
}

/// `contains_string_...?(node)` of the formatting cops: whether the source of a `str` or `dstr`
/// under the node satisfies `test`. Its `source` is the whole literal, only the opening for a
/// heredoc, and the search does not enter it.
struct Search<'t> {
    test: &'t dyn Fn(&str) -> bool,
    found: bool,
}

impl<'pr> Search<'_> {
    fn literal(&mut self, node: &Node<'pr>) {
        self.found |= !is_heredoc(node) && (self.test)(node_text(node));
    }

    /// The `str` children of a regexp, `xstr` or `dsym`, one per line.
    fn content(&mut self, content: &[u8], opening: &[u8]) {
        for (s, e) in line_spans(content, quoting(opening).0) {
            self.found |= std::str::from_utf8(&content[s..e]).is_ok_and(self.test);
        }
    }

    fn parts(&mut self, parts: NodeList<'pr>, opening: &[u8]) {
        for p in parts.iter() {
            match p.as_string_node().filter(|s| s.opening_loc().is_none()) {
                Some(s) => self.content(s.content_loc().as_slice(), opening),
                None => self.visit(&p),
            }
        }
    }
}

impl<'pr> Visit<'pr> for Search<'_> {
    fn visit_string_node(&mut self, node: &ruby_prism::StringNode<'pr>) {
        self.literal(&node.as_node());
    }
    fn visit_interpolated_string_node(&mut self, node: &ruby_prism::InterpolatedStringNode<'pr>) {
        self.literal(&node.as_node());
    }
    fn visit_x_string_node(&mut self, node: &ruby_prism::XStringNode<'pr>) {
        self.content(node.content_loc().as_slice(), node.opening_loc().as_slice());
    }
    fn visit_interpolated_x_string_node(&mut self, node: &ruby_prism::InterpolatedXStringNode<'pr>) {
        self.parts(node.parts(), node.opening_loc().as_slice());
    }
    fn visit_symbol_node(&mut self, node: &ruby_prism::SymbolNode<'pr>) {
        // Only a `dsym` has `str` children; a one-line symbol is a `sym`.
        if is_parser_dsym(&node.as_node(), 3.4)
            && let (Some(o), Some(v)) = (node.opening_loc(), node.value_loc())
        {
            self.content(v.as_slice(), o.as_slice());
        }
    }
    fn visit_interpolated_symbol_node(&mut self, node: &ruby_prism::InterpolatedSymbolNode<'pr>) {
        let opening = node.opening_loc();
        self.parts(node.parts(), opening.as_ref().map(|o| o.as_slice()).unwrap_or_default());
    }
    fn visit_regular_expression_node(&mut self, node: &ruby_prism::RegularExpressionNode<'pr>) {
        self.content(node.content_loc().as_slice(), node.opening_loc().as_slice());
    }
    fn visit_interpolated_regular_expression_node(&mut self, node: &ruby_prism::InterpolatedRegularExpressionNode<'pr>) {
        self.parts(node.parts(), node.opening_loc().as_slice());
    }
    fn visit_match_last_line_node(&mut self, node: &ruby_prism::MatchLastLineNode<'pr>) {
        self.content(node.content_loc().as_slice(), node.opening_loc().as_slice());
    }
    fn visit_interpolated_match_last_line_node(&mut self, node: &ruby_prism::InterpolatedMatchLastLineNode<'pr>) {
        self.parts(node.parts(), node.opening_loc().as_slice());
    }
}

/// The formatting cops' `on_send`: a decorator call one of whose arguments holds a string whose
/// source satisfies `test`. The offense is on the first argument.
pub fn check_formatting(
    cx: &mut Cx,
    node: &Node,
    decorators: &[&str],
    test: &dyn Fn(&str) -> bool,
    message: impl Fn(&str) -> String,
) {
    let call = node.as_call_node().unwrap();
    if is_csend(&call) || !selector(&call).is_some_and(|s| decorators.contains(&s)) {
        return;
    }
    let args = send_args(&call);
    let Some(first) = args.first() else { return };
    let mut search = Search { test, found: false };
    args.iter().for_each(|a| search.visit(a));
    if search.found {
        let (start, end) = helpers::node_types::range(first);
        cx.add(start, end, message(method_name(&call)));
    }
}

/// `str.match(/\#{[^}]+}/)`
pub fn interpolates(source: &str) -> bool {
    static RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"#\{[^}]+\}").unwrap());
    RE.is_match(source)
}
