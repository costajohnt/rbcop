//! rubocop-rspec's shared pieces: `RuboCop::RSpec::Language` (the configurable DSL names under
//! `RSpec: Language`) and its node matchers, the ExampleGroup/Example/Hook concepts and the mixins
//! (TopLevelGroup, InsideExampleGroup, EmptyLineSeparation, FinalEndLocation, CommentsHelp,
//! MoveNode, Metadata, SkipOrPending, Variable).
//!
//! Parser-gem view: a Prism `CallNode` whose `block()` is a `BlockNode` stands for parser's
//! `block` / `numblock` / `itblock` node (the call is its `send_node`); any other `CallNode` is a
//! `send`. Matchers take the node a cop would match in RuboCop in that sense.

use crate::prelude::*;
use ruby_prism::{BlockNode, CallNode, Visit};
use std::sync::Arc;

/// `RSpec: Language` of one config (RuboCop::RSpec::Language.config).
#[derive(Default, Debug)]
pub struct Language {
    pub eg_regular: List,
    pub eg_skipped: List,
    pub eg_focused: List,
    pub ex_regular: List,
    pub ex_focused: List,
    pub ex_skipped: List,
    pub ex_pending: List,
    pub expectations: List,
    pub helpers: List,
    pub hooks: List,
    pub error_matchers: List,
    pub inc_examples: List,
    pub inc_context: List,
    pub sg_examples: List,
    pub sg_context: List,
    pub subjects: List,
}

/// One `Language` list. A list set to `~` (or under a group set to `~`) is gone after the merge, and
/// rubocop-rspec reads it bare (`Language.config['Includes']['Examples'].include?(...)`), so asking
/// it raises NoMethodError: a cop error at the node being inspected.
#[derive(Default, Debug)]
pub struct List(Option<Vec<String>>);

impl List {
    pub fn has(&self, name: &str) -> bool {
        match &self.0 {
            Some(list) => list.iter().any(|s| s == name),
            None => panic!("undefined method 'include?' for nil"),
        }
    }
}

fn has(list: &List, name: &str) -> bool {
    list.has(name)
}

impl Language {
    /// `m` is None when `Language` itself is gone (`Language: ~`): every list is then nil.
    fn from_map(m: Option<&Map>) -> Self {
        // `include?(element.to_s)`: only string entries can match a method name.
        let list = |m: Option<&Map>, k: &str| -> List {
            List(match m.and_then(|m| m.get(k)) {
                Some(Value::Seq(items)) => {
                    Some(items.iter().filter_map(|v| if let Value::Str(s) = v { Some(s.clone()) } else { None }).collect())
                }
                None | Some(Value::Null) => None,
                _ => Some(Vec::new()),
            })
        };
        let eg = m.and_then(|m| m.map("ExampleGroups"));
        let ex = m.and_then(|m| m.map("Examples"));
        let inc = m.and_then(|m| m.map("Includes"));
        let sg = m.and_then(|m| m.map("SharedGroups"));
        Language {
            eg_regular: list(eg, "Regular"),
            eg_skipped: list(eg, "Skipped"),
            eg_focused: list(eg, "Focused"),
            ex_regular: list(ex, "Regular"),
            ex_focused: list(ex, "Focused"),
            ex_skipped: list(ex, "Skipped"),
            ex_pending: list(ex, "Pending"),
            expectations: list(m, "Expectations"),
            helpers: list(m, "Helpers"),
            hooks: list(m, "Hooks"),
            error_matchers: list(m, "ErrorMatchers"),
            inc_examples: list(inc, "Examples"),
            inc_context: list(inc, "Context"),
            sg_examples: list(sg, "Examples"),
            sg_context: list(sg, "Context"),
            subjects: list(m, "Subjects"),
        }
    }

    pub fn example_group(&self, n: &str) -> bool {
        has(&self.eg_regular, n) || has(&self.eg_skipped, n) || has(&self.eg_focused, n)
    }
    pub fn example(&self, n: &str) -> bool {
        has(&self.ex_regular, n) || has(&self.ex_focused, n) || has(&self.ex_skipped, n) || has(&self.ex_pending, n)
    }
    pub fn expectation(&self, n: &str) -> bool {
        has(&self.expectations, n)
    }
    pub fn helper(&self, n: &str) -> bool {
        has(&self.helpers, n)
    }
    pub fn hook(&self, n: &str) -> bool {
        has(&self.hooks, n)
    }
    pub fn error_matcher(&self, n: &str) -> bool {
        has(&self.error_matchers, n)
    }
    pub fn include(&self, n: &str) -> bool {
        has(&self.inc_examples, n) || has(&self.inc_context, n)
    }
    pub fn shared_group(&self, n: &str) -> bool {
        has(&self.sg_examples, n) || has(&self.sg_context, n)
    }
    pub fn subject(&self, n: &str) -> bool {
        has(&self.subjects, n)
    }
    /// `Language::ALL.all`: any concept, Runners included.
    pub fn any(&self, n: &str) -> bool {
        self.error_matcher(n)
            || self.example_group(n)
            || self.example(n)
            || self.expectation(n)
            || self.helper(n)
            || self.hook(n)
            || self.include(n)
            || is_runner(n)
            || self.shared_group(n)
            || self.subject(n)
    }
}

/// Offenses a cop collects in `find` and adds afterwards with `add`. RuboCop's add_offense is
/// immediate, so when `find` raises (a nil `Language` list) the ones found before it are still
/// added, and then the raise goes on to the cop error.
pub fn add_found<T>(cx: &mut Cx, find: impl FnOnce(&Cx, &mut Vec<T>), mut add: impl FnMut(&mut Cx, T)) {
    let mut found = Vec::new();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| find(cx, &mut found)));
    for t in found {
        add(cx, t);
    }
    if let Err(payload) = result {
        std::panic::resume_unwind(payload);
    }
}

/// The Prism nodes parser's on_send is called for: a CallNode, and the attribute or index `send` of
/// an op-assign (`a.b += 1`, `a[k] ||= 1`) or a multiple-assignment target (`a.b, c[k] = ...`),
/// which have no CallNode of their own. [`on_send`] tells which of them really are a `send`.
pub const SEND_KINDS: &[usize] = &[
    kind::CALL_NODE,
    kind::CALL_OPERATOR_WRITE_NODE,
    kind::CALL_OR_WRITE_NODE,
    kind::CALL_AND_WRITE_NODE,
    kind::CALL_TARGET_NODE,
    kind::INDEX_OPERATOR_WRITE_NODE,
    kind::INDEX_OR_WRITE_NODE,
    kind::INDEX_AND_WRITE_NODE,
    kind::INDEX_TARGET_NODE,
];

/// Whether parser's on_send (not on_csend) is called for `node`, one of [`SEND_KINDS`]: not for a
/// `&.` call, nor for the `=~` call of a `match_with_lvasgn` (`/(?<a>.)/ =~ s`).
pub fn on_send(ancestors: &[Node], node: &Node) -> bool {
    let csend = match node {
        Node::CallNode { .. } => {
            if ancestors.last().is_some_and(|p| p.as_match_write_node().is_some()) {
                return false;
            }
            is_csend(&node.as_call_node().unwrap())
        }
        Node::CallOperatorWriteNode { .. } => node.as_call_operator_write_node().unwrap().is_safe_navigation(),
        Node::CallOrWriteNode { .. } => node.as_call_or_write_node().unwrap().is_safe_navigation(),
        Node::CallAndWriteNode { .. } => node.as_call_and_write_node().unwrap().is_safe_navigation(),
        Node::CallTargetNode { .. } => node.as_call_target_node().unwrap().is_safe_navigation(),
        Node::IndexOperatorWriteNode { .. } => node.as_index_operator_write_node().unwrap().is_safe_navigation(),
        Node::IndexOrWriteNode { .. } => node.as_index_or_write_node().unwrap().is_safe_navigation(),
        Node::IndexAndWriteNode { .. } => node.as_index_and_write_node().unwrap().is_safe_navigation(),
        Node::IndexTargetNode { .. } => node.as_index_target_node().unwrap().is_safe_navigation(),
        _ => return false,
    };
    !csend
}

/// The receiver of a node in [`SEND_KINDS`] (parser's `send.receiver`).
pub fn send_receiver<'pr>(node: &Node<'pr>) -> Option<Node<'pr>> {
    match node {
        Node::CallNode { .. } => node.as_call_node().unwrap().receiver(),
        Node::CallOperatorWriteNode { .. } => node.as_call_operator_write_node().unwrap().receiver(),
        Node::CallOrWriteNode { .. } => node.as_call_or_write_node().unwrap().receiver(),
        Node::CallAndWriteNode { .. } => node.as_call_and_write_node().unwrap().receiver(),
        Node::CallTargetNode { .. } => Some(node.as_call_target_node().unwrap().receiver()),
        Node::IndexOperatorWriteNode { .. } => node.as_index_operator_write_node().unwrap().receiver(),
        Node::IndexOrWriteNode { .. } => node.as_index_or_write_node().unwrap().receiver(),
        Node::IndexAndWriteNode { .. } => node.as_index_and_write_node().unwrap().receiver(),
        Node::IndexTargetNode { .. } => Some(node.as_index_target_node().unwrap().receiver()),
        _ => None,
    }
}

/// A parser `block` on `super` / `zsuper` (`super(1) { }`, `super do end`): on_block runs for it,
/// and a `(block !(send ...) ...)` pattern matches it, but no `(block (send ...) ...)` one does.
pub fn super_block<'pr>(node: &Node<'pr>) -> Option<BlockNode<'pr>> {
    let b = match node {
        Node::SuperNode { .. } => node.as_super_node().unwrap().block()?,
        Node::ForwardingSuperNode { .. } => node.as_forwarding_super_node().unwrap().block()?.as_node(),
        _ => return None,
    };
    b.as_block_node().filter(is_plain)
}

/// `Runners.all`: `to`, `to_not`, `not_to`.
pub fn is_runner(n: &str) -> bool {
    matches!(n, "to" | "to_not" | "not_to")
}

/// `HookScopes.all`.
pub fn is_hook_scope(n: &str) -> bool {
    matches!(n, "each" | "example" | "context" | "all" | "suite")
}

/// The `RSpec: Language` config the running cop sees (RSpec::Base#on_new_investigation sets it from
/// `config['RSpec']['Language']`). Without rubocop-rspec's department config (only
/// rubocop-rspec_rails loaded, which RuboCop cannot run at all) the gem's defaults apply.
pub fn lang(cx: &Cx) -> Arc<Language> {
    cx.config
        .rspec_language
        .get_or_init(|| {
            static DEFAULT: LazyLock<Map> = LazyLock::new(|| {
                let yml = include_str!("../../config/plugins/rubocop-rspec.yml");
                match crate::config::value::parse_yaml(yml) {
                    Ok(Value::Map(m)) => m.map("RSpec").and_then(|r| r.map("Language")).cloned().unwrap_or_default(),
                    _ => Map::default(),
                }
            });
            let m = match cx.config.hash.map("RSpec") {
                Some(r) => r.map("Language"),
                None => Some(&*DEFAULT),
            };
            Arc::new(Language::from_map(m))
        })
        .clone()
}

/// The block a parser `any_block` node has: a `BlockNode` (not `&blk`).
pub fn block_of<'pr>(call: &CallNode<'pr>) -> Option<BlockNode<'pr>> {
    call.block().and_then(|b| b.as_block_node())
}

/// Parser's type for the block of `call`: Some(true) for `block`, Some(false) for numblock/itblock.
pub fn is_plain(block: &BlockNode) -> bool {
    !matches!(block.parameters().map(|p| kind::of(&p)), Some(kind::NUMBERED_PARAMETERS_NODE | kind::IT_PARAMETERS_NODE))
}

/// The call when `node` is parser `(block (send ...))` (a plain block, not numblock/itblock).
pub fn plain_block_call<'pr>(node: &Node<'pr>) -> Option<CallNode<'pr>> {
    let call = node.as_call_node()?;
    block_of(&call).filter(is_plain).map(|_| call)
}

/// The call when `node` is parser `any_block` with a send (a call with a `BlockNode`).
pub fn any_block_call<'pr>(node: &Node<'pr>) -> Option<CallNode<'pr>> {
    let call = node.as_call_node()?;
    block_of(&call).map(|_| call)
}

/// The call when `node` is a parser `send`/`csend` (a call without a `BlockNode`).
pub fn send_call<'pr>(node: &Node<'pr>) -> Option<CallNode<'pr>> {
    let call = node.as_call_node()?;
    block_of(&call).is_none().then_some(call)
}

/// `(send nil? :name ...)`: a receiver-less plain send (no literal block, not `&.`).
pub fn nil_send<'pr>(node: &Node<'pr>, name: &str) -> Option<CallNode<'pr>> {
    send_call(node).filter(|c| c.receiver().is_none() && method_name(c) == name)
}

/// `(send nil? :name)`: as `nil_send`, without arguments.
pub fn bare_send<'pr>(node: &Node<'pr>, name: &str) -> Option<CallNode<'pr>> {
    nil_send(node, name).filter(|c| send_args(c).is_empty())
}

/// `(send _ :name ...)`: a plain send (no literal block, not `&.`) named `name`.
pub fn plain_send<'pr>(node: &Node<'pr>, name: &str) -> Option<CallNode<'pr>> {
    send_call(node).filter(|c| !is_csend(c) && method_name(c) == name)
}

/// Parser's `dsym` (interpolated or empty quoted symbol) rather than `sym`.
pub fn is_dsym(cx: &Cx, node: &Node) -> bool {
    is_parser_dsym(node, cx.src.target_ruby)
}

/// Parser's `sym` node.
pub fn is_sym(cx: &Cx, node: &Node) -> bool {
    node.as_symbol_node().is_some() && !is_dsym(cx, node)
}

/// Parser's `str` node (a non-interpolated string that parser does not make a `dstr`).
pub fn is_str(node: &Node) -> bool {
    node.as_string_node().is_some() && !is_parser_dstr(node)
}

/// Parser's `dstr` node.
pub fn is_dstr(node: &Node) -> bool {
    node.as_interpolated_string_node().is_some() || (node.as_string_node().is_some() && is_parser_dstr(node))
}

/// The value of parser's `str` node, or of the first child of a `dstr` when that is a `str`:
/// `{(str #pred?) (dstr (str #pred?) ...)}`.
pub fn str_or_dstr_head(node: &Node) -> Option<String> {
    if is_str(node) {
        return Some(String::from_utf8_lossy(node.as_string_node().unwrap().unescaped()).into_owned());
    }
    if let Some(s) = node.as_string_node() {
        // A multi-line literal: parser's first `str` child is its first line.
        let v = String::from_utf8_lossy(s.unescaped()).into_owned();
        return Some(match v.find('\n') {
            Some(i) => v[..=i].to_string(),
            None => v,
        });
    }
    let first = node.as_interpolated_string_node()?.parts().iter().next()?;
    let s = first.as_string_node()?;
    let v = String::from_utf8_lossy(s.unescaped()).into_owned();
    Some(match v.find('\n') {
        Some(i) => v[..=i].to_string(),
        None => v,
    })
}

/// rubocop-ast `single_line?` of a parser node: a block compares its `{`/`do` and `}`/`end` lines,
/// anything else its first and last lines.
pub fn single_line(src: &crate::source::Source, node: &Node) -> bool {
    if let Some(b) = node.as_call_node().as_ref().and_then(block_of) {
        return src.line_of(b.opening_loc().start_offset()) == src.line_of(b.closing_loc().start_offset());
    }
    let loc = node.location();
    src.line_of(loc.start_offset()) == src.line_of(loc.end_offset())
}

/// `node.right_sibling` for a statement in a parser `begin` (None otherwise).
pub fn right_sibling<'pr>(ancestors: &[Node<'pr>], node: &Node) -> Option<Node<'pr>> {
    let (items, i) = begin_siblings(ancestors, node)?;
    items.into_iter().nth(i + 1)
}

/// rubocop-ast `DstrNode#value` (and `StrNode#value`): str children's values, other children's
/// source (`#@x` without its `#`).
pub fn dstr_value(node: &Node) -> String {
    fn bytes(node: &Node, out: &mut Vec<u8>) {
        if let Some(s) = node.as_string_node() {
            out.extend(s.unescaped());
            return;
        }
        let Some(i) = node.as_interpolated_string_node() else {
            out.extend(node_text(node).as_bytes());
            return;
        };
        for part in i.parts().iter() {
            match part {
                Node::StringNode { .. } | Node::InterpolatedStringNode { .. } => bytes(&part, out),
                Node::EmbeddedVariableNode { .. } => {
                    out.extend(node_text(&part.as_embedded_variable_node().unwrap().variable()).as_bytes())
                }
                _ => out.extend(node_text(&part).as_bytes()),
            }
        }
    }
    let mut out = Vec::new();
    bytes(node, &mut out);
    String::from_utf8_lossy(&out).into_owned()
}

/// The first parser argument of a `|...|` block parameter list: its range and `name` (`""` when
/// anonymous; None for a destructuring `(a, b)`, which has no name). None without any argument.
pub fn first_block_param(p: &ruby_prism::BlockParametersNode) -> Option<(usize, usize, Option<String>)> {
    let named = |n: &Node, name: Option<ruby_prism::ConstantId>| {
        let (s, e) = node_range(n);
        Some((s, e, Some(name.map(|c| String::from_utf8_lossy(c.as_slice()).into_owned()).unwrap_or_default())))
    };
    if let Some(params) = p.parameters() {
        let first = params
            .requireds()
            .iter()
            .chain(params.optionals().iter())
            .chain(params.rest().filter(|r| r.as_implicit_rest_node().is_none()))
            .chain(params.posts().iter())
            .chain(params.keywords().iter())
            .chain(params.keyword_rest())
            .chain(params.block().map(|b| b.as_node()))
            .next();
        if let Some(n) = first {
            return match &n {
                Node::RequiredParameterNode { .. } => named(&n, Some(n.as_required_parameter_node().unwrap().name())),
                Node::OptionalParameterNode { .. } => named(&n, Some(n.as_optional_parameter_node().unwrap().name())),
                Node::RestParameterNode { .. } => named(&n, n.as_rest_parameter_node().unwrap().name()),
                Node::RequiredKeywordParameterNode { .. } => {
                    named(&n, Some(n.as_required_keyword_parameter_node().unwrap().name()))
                }
                Node::OptionalKeywordParameterNode { .. } => {
                    named(&n, Some(n.as_optional_keyword_parameter_node().unwrap().name()))
                }
                Node::KeywordRestParameterNode { .. } => named(&n, n.as_keyword_rest_parameter_node().unwrap().name()),
                Node::BlockParameterNode { .. } => named(&n, n.as_block_parameter_node().unwrap().name()),
                _ => {
                    let (s, e) = node_range(&n);
                    Some((s, e, None))
                }
            };
        }
    }
    let local = p.locals().iter().next()?;
    named(&local, local.as_block_local_variable_node().map(|l| l.name()))
}

/// The parser node a Prism statement list stands for: its single statement, nil when empty, the
/// list itself (a `begin`) otherwise.
pub fn parser_body<'pr>(stmts: Option<Node<'pr>>) -> Option<Node<'pr>> {
    let node = stmts?;
    match node.as_statements_node() {
        Some(s) => {
            let mut items: Vec<Node> = s.body().iter().collect();
            match items.len() {
                0 => None,
                1 => items.pop(),
                _ => Some(node),
            }
        }
        None => Some(node),
    }
}

/// The children of a parser `begin`: a 2+ statement list or parentheses (`(a; b)`, `(a)`).
pub fn begin_children<'pr>(node: &Node<'pr>) -> Option<Vec<Node<'pr>>> {
    if let Some(s) = node.as_statements_node() {
        return Some(s.body().iter().collect());
    }
    let p = node.as_parentheses_node()?;
    Some(match p.body() {
        None => Vec::new(),
        Some(b) => match b.as_statements_node() {
            Some(s) => s.body().iter().collect(),
            None => vec![b],
        },
    })
}

/// rubocop-ast `branches` of an `if` (IfNode/UnlessNode, elsif chains flattened) or `case`;
/// None for other nodes.
pub fn branches<'pr>(node: &Node<'pr>) -> Option<Vec<Option<Node<'pr>>>> {
    if let Some(i) = node.as_if_node() {
        let mut out = vec![parser_body(i.statements().map(|s| s.as_node()))];
        match i.subsequent() {
            None => {}
            Some(sub) => {
                if let Some(e) = sub.as_else_node() {
                    out.push(parser_body(e.statements().map(|s| s.as_node())));
                } else if sub.as_if_node().is_some() {
                    out.extend(branches(&sub)?);
                }
            }
        }
        return Some(out);
    }
    if let Some(u) = node.as_unless_node() {
        let mut out = vec![parser_body(u.statements().map(|s| s.as_node()))];
        if let Some(e) = u.else_clause() {
            out.push(parser_body(e.statements().map(|s| s.as_node())));
        }
        return Some(out);
    }
    let c = node.as_case_node()?;
    let mut out: Vec<Option<Node>> = c
        .conditions()
        .iter()
        .map(|w| parser_body(w.as_when_node().and_then(|w| w.statements()).map(|s| s.as_node())))
        .collect();
    if let Some(e) = c.else_clause() {
        out.push(parser_body(e.statements().map(|s| s.as_node())));
    }
    Some(out)
}
/// Whether a docstring correction (text built from the literal's value, written back between the
/// first opening and the last closing delimiter) is inert there. RuboCop splices the unescaped
/// value, which can close the literal early or start an interpolation; rbcop withholds the
/// correction otherwise (docs/known-gaps.md). Inert: the string parts' text (runs of adjacent
/// parts joined) has no backslash and none of the delimiter's characters, and, where the result
/// interpolates, no `#{`, `#@` or `#$`; an adjacent-literal concatenation (`'a' \ 'b'`) must be
/// made of plain quoted literals, the first opening with the quote the last closes with.
pub fn docstring_inert(node: &Node) -> bool {
    fn opening<'a>(node: &Node<'a>) -> Option<&'a [u8]> {
        match node.as_interpolated_string_node() {
            Some(i) => i.opening_loc().map(|l| l.as_slice()),
            None => node.as_string_node()?.opening_loc().map(|l| l.as_slice()),
        }
    }
    fn closing<'a>(node: &Node<'a>) -> Option<&'a [u8]> {
        match node.as_interpolated_string_node() {
            Some(i) => i.closing_loc().map(|l| l.as_slice()),
            None => node.as_string_node()?.closing_loc().map(|l| l.as_slice()),
        }
    }
    /// The literals of a concatenation, flattened.
    fn literals<'pr>(node: Node<'pr>, out: &mut Vec<Node<'pr>>) {
        match node.as_interpolated_string_node() {
            Some(i) if i.opening_loc().is_none() => i.parts().iter().for_each(|p| literals(p, out)),
            _ => out.push(node),
        }
    }
    /// The text as it is spliced, in runs between `#{...}` parts (adjacent parts' values join).
    fn values<'pr>(node: &Node<'pr>, out: &mut Vec<Vec<u8>>) {
        if let Some(s) = node.as_string_node() {
            out.last_mut().unwrap().extend(s.unescaped());
        } else if let Some(i) = node.as_interpolated_string_node() {
            i.parts().iter().for_each(|p| values(&p, out));
        } else if let Some(v) = node.as_embedded_variable_node() {
            out.last_mut().unwrap().extend(node_text(&v.variable()).as_bytes());
        } else {
            out.push(Vec::new());
        }
    }
    let single = match node.as_interpolated_string_node() {
        Some(i) => i.opening_loc().is_some(),
        None => node.as_string_node().is_some_and(|s| s.opening_loc().is_some()),
    };
    let mut owned = Vec::new();
    if !single {
        for p in node.as_interpolated_string_node().map(|i| i.parts().iter().collect::<Vec<_>>()).unwrap_or_default() {
            literals(p, &mut owned);
        }
    }
    let parts: Vec<&Node> = if single { vec![node] } else { owned.iter().collect() };
    let Some(open) = parts.first().and_then(|p| opening(p)) else { return false };
    let Some(close) = parts.last().and_then(|p| closing(p)) else { return false };
    if !single
        && !(matches!(open, b"'" | b"\"")
            && open == close
            && parts.iter().all(|p| matches!(opening(p), Some(b"'" | b"\"")) && matches!(closing(p), Some(b"'" | b"\""))))
    {
        return false;
    }
    // the delimiter characters of the literal the text is written into
    let mut delims: Vec<u8> = close.to_vec();
    if let Some(&last) = open.last()
        && open.len() > 1
    {
        delims.push(last);
    }
    let interpolating = !(open == b"'" || open.starts_with(b"%q") || open.starts_with(b"%w") || open.starts_with(b"%i"));
    let mut runs = vec![Vec::new()];
    parts.iter().for_each(|p| values(p, &mut runs));
    runs.iter().all(|v| {
        !v.contains(&b'\\')
            && !v.iter().any(|b| delims.contains(b))
            && !(interpolating && [b"#{", b"#@", b"#$"].iter().any(|seq| v.windows(2).any(|w| w == *seq)))
    })
}

/// The source of the interpolated code (`#{...}`, `#@x`) of a string literal's parts, in order.
fn embedded_code<'a>(node: &Node, text: &'a str) -> Vec<&'a str> {
    let Some(i) = node.as_interpolated_string_node() else { return Vec::new() };
    let code = i.parts().iter().filter(|p| p.as_string_node().is_none()).map(|p| node_range(&p));
    code.map(|(s, e)| &text[s..e]).collect()
}

/// Whether a heredoc is opened on a line of `range`: its body starts at a line break that replacing
/// a literal of several lines (`'a' \` / `'b'`) may remove or add.
pub fn heredoc_opened_on_lines(cx: &Cx, (start, end): (usize, usize)) -> bool {
    let (first, last) = (cx.src.line_of(start), cx.src.line_of(end));
    let opener = |t: &crate::source::Token| t.kind == ruby_prism_sys::PM_TOKEN_HEREDOC_START;
    cx.src.tokens().iter().any(|t| opener(t) && (first..=last).contains(&cx.src.line_of(t.start)))
}

/// Whether replacing `replaced`, which holds `original`, with `new` leaves every heredoc body in
/// place: it starts at the line break after its opener, so where one is opened neither may span lines.
pub fn keeps_heredocs(cx: &Cx, original: &Node, replaced: (usize, usize), new: &str) -> bool {
    let one_line = !cx.src.slice(replaced.0, replaced.1).contains('\n') && !new.contains('\n');
    !is_heredoc(original) && (one_line || !heredoc_opened_on_lines(cx, replaced))
}

/// Whether `open` + `content` + `close`, parsed alone, is one string literal with these delimiters
/// and the interpolated code of `original`: text written back into it has not become code. See also
/// `keeps_heredocs`.
pub fn same_string_literal(cx: &Cx, original: &Node, open: &str, content: &str, close: &str) -> bool {
    let literal = format!("{open}{content}{close}");
    let mut buf = Vec::new();
    let parsed = helpers::reparsed_equivalence::parse_clean(&literal, &mut buf, cx.src.version, cx.src.legacy());
    let Some(result) = parsed else { return false };
    let root = result.node();
    let statements: Vec<Node> = root.as_program_node().unwrap().statements().body().iter().collect();
    let [node] = &statements[..] else { return false };
    let delimiters = match node {
        Node::StringNode { .. } => {
            let s = node.as_string_node().unwrap();
            s.opening_loc().zip(s.closing_loc())
        }
        Node::InterpolatedStringNode { .. } => {
            let s = node.as_interpolated_string_node().unwrap();
            s.opening_loc().zip(s.closing_loc())
        }
        _ => None,
    };
    delimiters.is_some_and(|(o, c)| o.as_slice() == open.as_bytes() && c.as_slice() == close.as_bytes())
        && node_range(node) == (0, literal.len())
        && embedded_code(node, &literal) == embedded_code(original, cx.src.text)
}

/// `same_string_literal` for a literal written with one-character quotes from the text of `original`.
pub fn is_quoted_string(cx: &Cx, original: &Node, literal: &str) -> bool {
    let (open, rest) = literal.split_at(1);
    let (content, close) = rest.split_at(rest.len() - 1);
    same_string_literal(cx, original, open, content, close)
}

/// A parser `dstr` whose first child is a `str` or `dstr`, or has a `sym` in it
/// (`(dstr ({str dstr `sym} ...) ...)`).
pub fn dstr_first_is_str(node: &Node) -> bool {
    if node.as_string_node().is_some() {
        return true;
    }
    let Some(first) = node.as_interpolated_string_node().and_then(|i| i.parts().iter().next()) else { return false };
    if matches!(kind::of(&first), kind::STRING_NODE | kind::INTERPOLATED_STRING_NODE) {
        return true;
    }
    struct V(bool);
    impl<'pr> Visit<'pr> for V {
        fn visit_symbol_node(&mut self, _: &ruby_prism::SymbolNode<'pr>) {
            self.0 = true;
        }
    }
    let mut v = V(false);
    v.visit(&first);
    v.0
}

/// def_node_search `(send nil? #Expectations.all ...)` under `node` (itself included), in order.
pub fn expectations<'pr>(l: &Language, node: &Node<'pr>) -> Vec<CallNode<'pr>> {
    struct V<'a, 'pr> {
        l: &'a Language,
        out: Vec<CallNode<'pr>>,
    }
    impl<'pr> Visit<'pr> for V<'_, 'pr> {
        fn visit_call_node(&mut self, n: &CallNode<'pr>) {
            if n.receiver().is_none() && self.l.expectation(method_name(n)) {
                self.out.push(n.as_node().as_call_node().unwrap());
            }
            ruby_prism::visit_call_node(self, n);
        }
    }
    let mut v = V { l, out: Vec::new() };
    v.visit(node);
    v.out
}

/// RuboCop::RSpec::Hook#scope of a hook call: "each", "context", "suite", or None.
pub fn hook_scope(call: &CallNode) -> Option<&'static str> {
    let Some(arg) = send_args(call).into_iter().next() else { return Some("each") };
    if arg.as_hash_node().is_some() || arg.as_keyword_hash_node().is_some() {
        return Some("each");
    }
    // scope_name: `scope_argument.to_a.first`
    let name: Option<String> = match kind::of(&arg) {
        kind::SYMBOL_NODE => Some(String::from_utf8_lossy(arg.as_symbol_node().unwrap().unescaped()).into_owned()),
        kind::CALL_NODE => {
            let c = arg.as_call_node().unwrap();
            if c.receiver().is_some() || block_of(&c).is_some() {
                return None;
            }
            None
        }
        kind::CONSTANT_READ_NODE => None,
        kind::LOCAL_VARIABLE_READ_NODE => {
            Some(String::from_utf8_lossy(arg.as_local_variable_read_node().unwrap().name().as_slice()).into_owned())
        }
        _ => return None,
    };
    match name.as_deref() {
        None | Some("each" | "example") => Some("each"),
        Some("context" | "all") => Some("context"),
        Some("suite") => Some("suite"),
        _ => None,
    }
}

/// Variable#variable_definition? of a let/subject (block or block-pass send): the name argument,
/// `(send nil? {#Subjects.all #Helpers.all} $({any_sym str dstr} ...) ...)`.
pub fn variable_definition<'pr>(_cx: &Cx, l: &Language, node: &Node<'pr>) -> Option<Node<'pr>> {
    let call = node.as_call_node()?;
    // NodePattern checks the arity before it calls the predicates.
    let first = send_args(&call).into_iter().next()?;
    let n = method_name(&call);
    if call.receiver().is_some() || !(l.subject(n) || l.helper(n)) {
        return None;
    }
    matches!(kind::of(&first), kind::SYMBOL_NODE | kind::INTERPOLATED_SYMBOL_NODE | kind::STRING_NODE | kind::INTERPOLATED_STRING_NODE)
        .then_some(first)
}

/// rubocop-ast `node.child_nodes` (the node children, in parser order) of the parser node `node`
/// stands for, as far as cops look for sends and blocks in it. A block's send is a parser child
/// with no Prism node of its own (the block call is the block): it is left out, and so is the send
/// of an index or attribute op-assign (`a[k] += 1`); callers that ask a list of those do so on
/// their own.
pub fn child_nodes<'pr>(node: &Node<'pr>) -> Vec<Node<'pr>> {
    if let Some(cs) = begin_children(node) {
        return cs;
    }
    // (block send args body) / (block (super ...) args body): the args, then the body
    let block = match node {
        Node::CallNode { .. } => node.as_call_node().and_then(|c| block_of(&c)),
        Node::SuperNode { .. } => node.as_super_node().unwrap().block().and_then(|b| b.as_block_node()),
        Node::ForwardingSuperNode { .. } => node.as_forwarding_super_node().unwrap().block(),
        _ => None,
    };
    if let Some(b) = block {
        let mut out: Vec<Node> = b.parameters().into_iter().collect();
        out.extend(parser_body(b.body()));
        return out;
    }
    if let Some(c) = node.as_call_node() {
        return c.receiver().into_iter().chain(send_args(&c)).collect();
    }
    if let Some(b) = node.as_begin_node().filter(|b| b.begin_keyword_loc().is_some()) {
        // kwbegin: its statements, or the rescue/ensure it wraps
        if b.rescue_clause().is_none() && b.ensure_clause().is_none() {
            return b.statements().map(|s| s.body().iter().collect()).unwrap_or_default();
        }
        return Vec::new();
    }
    if let Some(r) = node.as_rescue_modifier_node() {
        // (rescue expr (resbody nil nil rescue_expr) nil)
        return vec![r.expression()];
    }
    if let Some(u) = node.as_unless_node() {
        // (if cond else_body then_body)
        let mut out = vec![u.predicate()];
        out.extend(parser_body(u.else_clause().and_then(|e| e.statements()).map(|s| s.as_node())));
        out.extend(parser_body(u.statements().map(|s| s.as_node())));
        return out;
    }
    // Prism's direct children, a statement list standing for its single statement (or a `begin`),
    // the arguments of a keyword (`return a, b`) and an `else` standing for their contents
    struct V<'pr> {
        depth: usize,
        out: Vec<Node<'pr>>,
        root: (usize, (usize, usize)),
    }
    macro_rules! typed_children {
        ($($f:ident: $t:ident,)*) => {$(
            fn $f(&mut self, node: &ruby_prism::$t<'pr>) {
                let n = node.as_node();
                if self.depth == 1 && (kind::of(&n), node_range(&n)) != self.root {
                    self.out.push(n);
                }
            }
        )*};
    }
    impl<'pr> Visit<'pr> for V<'pr> {
        fn visit_branch_node_enter(&mut self, node: Node<'pr>) {
            self.enter(node);
        }
        fn visit_branch_node_leave(&mut self) {
            self.depth -= 1;
        }
        fn visit_leaf_node_enter(&mut self, node: Node<'pr>) {
            self.enter(node);
        }
        fn visit_leaf_node_leave(&mut self) {
            self.depth -= 1;
        }
        // children Prism visits by their type skip the enter hooks: one of the root is a child
        // too, and nothing below it is
        typed_children! {
            visit_arguments_node: ArgumentsNode,
            visit_block_argument_node: BlockArgumentNode,
            visit_block_node: BlockNode,
            visit_block_parameter_node: BlockParameterNode,
            visit_call_node: CallNode,
            visit_constant_path_node: ConstantPathNode,
            visit_else_node: ElseNode,
            visit_ensure_node: EnsureNode,
            visit_local_variable_target_node: LocalVariableTargetNode,
            visit_parameters_node: ParametersNode,
            visit_rescue_node: RescueNode,
            visit_splat_node: SplatNode,
            visit_statements_node: StatementsNode,
        }
    }
    impl<'pr> V<'pr> {
        fn enter(&mut self, node: Node<'pr>) {
            self.depth += 1;
            if self.depth == 2 {
                self.out.push(node);
            }
        }
    }
    let mut v = V { depth: 0, out: Vec::new(), root: (kind::of(node), node_range(node)) };
    v.visit(node);
    let mut out = Vec::new();
    for c in v.out {
        if let Some(a) = c.as_arguments_node() {
            out.extend(a.arguments().iter());
        } else if let Some(e) = c.as_else_node() {
            out.extend(parser_body(e.statements().map(|s| s.as_node())));
        } else if c.as_statements_node().is_some() {
            out.extend(parser_body(Some(c)));
        } else {
            out.push(c);
        }
    }
    out
}

/// SkipOrPending#skipped_in_metadata?: `{(send _ _ <(sym {:skip :pending}) ...>)
/// (send _ _ ... (hash <(pair (sym {:skip :pending}) { true str dstr }) ...>))}`
pub fn skipped_in_metadata(cx: &Cx, call: &CallNode) -> bool {
    if is_csend(call) {
        return false;
    }
    let args = send_args(call);
    let key = |n: &Node| is_sym(cx, n) && matches!(helpers::rails::sym_value(n).as_deref(), Some("skip" | "pending"));
    if args.iter().any(&key) {
        return true;
    }
    let Some(pairs) = args.last().and_then(helpers::rails::hash_elements) else { return false };
    pairs.iter().filter_map(|p| p.as_assoc_node()).any(|p| {
        let v = p.value();
        key(&p.key()) && (v.as_true_node().is_some() || is_str(&v) || is_dstr(&v))
    })
}

/// SkipOrPending#skip_or_pending_inside_block?: `(block <(send nil? {:skip :pending} ...) ...>)`,
/// a direct child of the block: its own send or its single body statement.
pub fn skip_or_pending_inside_block(node: &Node) -> bool {
    let Some(c) = plain_block_call(node) else { return false };
    if !is_csend(&c) && c.receiver().is_none() && matches!(method_name(&c), "skip" | "pending") {
        return true;
    }
    parser_body(block_body(&c)).is_some_and(|b| {
        send_call(&b).is_some_and(|s| s.receiver().is_none() && matches!(method_name(&s), "skip" | "pending"))
    })
}

/// A structural key of an optional node (rubocop-ast nodes compare by type and children): its parser
/// s-expression, `nil` for none.
pub fn skey(src: &crate::source::Source, node: Option<&Node>) -> String {
    node.map_or("nil".to_string(), |n| {
        helpers::parser_sexp::sexp(n, src).unwrap_or_else(|| format!("?{}", node_text(n)))
    })
}

/// Structural key of a list of nodes.
pub fn skeys(src: &crate::source::Source, nodes: &[Node]) -> String {
    let parts: Vec<String> = nodes.iter().map(|n| skey(src, Some(n))).collect();
    format!("[{}]", parts.join(", "))
}

/// RuboCop::RSpec::Example parts of an example block: (doc_string, metadata), as captured by
/// `(send _ _ $_ ...)` and `(send _ _ _ $...)` (None when the send has no argument).
pub fn example_parts<'pr>(call: &CallNode<'pr>) -> (Option<Node<'pr>>, Option<Vec<Node<'pr>>>) {
    let mut args = send_args(call).into_iter();
    match args.next() {
        None => (None, None),
        Some(first) => (Some(first), Some(args.collect())),
    }
}

/// RepeatedItems#find_repeated_groups: items grouped by key (first appearance order), groups of
/// two or more.
pub fn repeated_groups<T>(items: Vec<(String, T)>) -> Vec<Vec<T>> {
    let mut groups: Vec<(String, Vec<T>)> = Vec::new();
    for (key, item) in items {
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, v)) => v.push(item),
            None => groups.push((key, vec![item])),
        }
    }
    groups.into_iter().map(|(_, v)| v).filter(|v| v.len() > 1).collect()
}

/// RepeatedItems#add_repeated_lines' message part: the other items' first lines, as Ruby prints
/// an array (`[3, 7]`).
pub fn lines_list(lines: &[usize]) -> String {
    format!("[{}]", lines.iter().map(|l| l.to_string()).collect::<Vec<_>>().join(", "))
}

/// The statements of a parser `begin` for an `on_begin` cop visiting a StatementsNode: two or more
/// statements, not the direct body of a plain `begin ... end` (a `kwbegin`).
pub fn begin_statements<'pr>(cx: &Cx, node: &Node<'pr>) -> Option<Vec<Node<'pr>>> {
    let stmts: Vec<Node> = node.as_statements_node()?.body().iter().collect();
    let kwbegin = cx.ancestors.last().and_then(|p| p.as_begin_node()).is_some_and(|b| {
        b.begin_keyword_loc().is_some() && b.rescue_clause().is_none() && b.ensure_clause().is_none() && b.else_clause().is_none()
    });
    (stmts.len() > 1 && !kwbegin).then_some(stmts)
}

/// def_node_search `(pair (sym $_key) (sym $_value))` in a node: each symbol pair's names.
pub fn each_sym_pair(cx: &Cx, node: &Node, f: &mut dyn FnMut(&str, &str)) {
    struct V<'a, 'b> {
        target: f64,
        f: &'a mut dyn FnMut(&str, &str),
        _p: std::marker::PhantomData<&'b ()>,
    }
    impl<'pr> Visit<'pr> for V<'_, '_> {
        fn visit_assoc_node(&mut self, n: &ruby_prism::AssocNode<'pr>) {
            let (k, v) = (n.key(), n.value());
            let sym = |x: &Node| x.as_symbol_node().is_some() && !is_parser_dsym(x, self.target);
            if sym(&k) && sym(&v) {
                let kv = helpers::rails::sym_value(&k).unwrap_or_default();
                let vv = helpers::rails::sym_value(&v).unwrap_or_default();
                (self.f)(&kv, &vv);
            }
            ruby_prism::visit_assoc_node(self, n);
        }
    }
    V { target: cx.src.target_ruby, f, _p: std::marker::PhantomData }.visit(node);
}

/// RuboCop::RSpec::AlignLetBrace#offending_tokens: single-line `let` blocks whose `{`/`do`
/// (`left`) or `}`/`end` is not at its chunk's maximum column, with the spaces to insert.
pub fn align_let_brace(cx: &Cx, program: &Node, left: bool) -> Vec<((usize, usize), usize)> {
    struct V<'a> {
        l: &'a Language,
        src: &'a crate::source::Source<'a>,
        left: bool,
        /// (line, token range, token column)
        lets: Vec<(usize, (usize, usize), usize)>,
    }
    impl<'pr> Visit<'pr> for V<'_> {
        fn visit_call_node(&mut self, n: &CallNode<'pr>) {
            let node = n.as_node();
            if let Some(b) = block_of(n)
                && is_plain(&b)
                && let_(self.l, &node)
                && single_line(self.src, &node)
            {
                let tok = if self.left { b.opening_loc() } else { b.closing_loc() };
                let r = (tok.start_offset(), tok.end_offset());
                self.lets.push((self.src.line_of(node.location().start_offset()), r, self.src.column(r.0)));
            }
            ruby_prism::visit_call_node(self, n);
        }
    }
    let l = lang(cx);
    let mut v = V { l: &l, src: cx.src, left, lets: Vec::new() };
    v.visit(program);
    // adjacent_let_chunks: Enumerable#chunk on "a line after a gap"; a let after a gap is a chunk
    // of its own, the lets after it start the next one
    let mut chunks: Vec<(bool, Vec<usize>)> = Vec::new();
    let mut last_line: Option<usize> = None;
    for (i, &(line, _, _)) in v.lets.iter().enumerate() {
        last_line = match last_line {
            None => Some(line),
            Some(ll) if ll + 1 == line => Some(line),
            Some(_) => None,
        };
        let key = last_line.is_none();
        match chunks.last_mut() {
            Some((k, members)) if *k == key => members.push(i),
            _ => chunks.push((key, vec![i])),
        }
    }
    let mut out = Vec::new();
    for (i, &(_, range, column)) in v.lets.iter().enumerate() {
        // let_group_for: the chunk holding this let
        let Some((_, members)) = chunks.iter().find(|(_, m)| m.contains(&i)) else {
            continue;
        };
        let target = members.iter().map(|&j| v.lets[j].2).max().unwrap_or(column);
        if target != column {
            out.push((range, target - column));
        }
    }
    out
}

pub use crate::helpers::node_types::range as node_range;

/// `(const {nil? cbase} :RSpec)`
pub fn is_explicit_rspec(node: &Node) -> bool {
    helpers::parser_parent::is_top_const(node, "RSpec")
}

/// `#rspec?` receiver of a `send` (not `&.`): none, or `RSpec` / `::RSpec`.
pub fn rspec_recv(call: &CallNode) -> bool {
    !is_csend(call) && call.receiver().is_none_or(|r| is_explicit_rspec(&r))
}

/// Body of a block (parser's third child), if any.
pub fn block_body<'pr>(call: &CallNode<'pr>) -> Option<Node<'pr>> {
    block_of(call).and_then(|b| b.body())
}

/// `example_group?`: `(any_block (send #rspec? #ExampleGroups.all ...) ...)`
pub fn example_group(l: &Language, node: &Node) -> bool {
    any_block_call(node).is_some_and(|c| rspec_recv(&c) && l.example_group(method_name(&c)))
}

/// `shared_group?`: `(block (send #rspec? #SharedGroups.all ...) ...)`
pub fn shared_group(l: &Language, node: &Node) -> bool {
    plain_block_call(node).is_some_and(|c| rspec_recv(&c) && l.shared_group(method_name(&c)))
}

/// `spec_group?`: `(any_block (send #rspec? {#SharedGroups.all #ExampleGroups.all} ...) ...)`
pub fn spec_group(l: &Language, node: &Node) -> bool {
    any_block_call(node).is_some_and(|c| {
        let n = method_name(&c);
        rspec_recv(&c) && (l.shared_group(n) || l.example_group(n))
    })
}

/// `example_group_with_body?`: `(block (send #rspec? #ExampleGroups.all ...) args !nil?)`
pub fn example_group_with_body(l: &Language, node: &Node) -> bool {
    plain_block_call(node)
        .is_some_and(|c| rspec_recv(&c) && l.example_group(method_name(&c)) && block_body(&c).is_some())
}

/// `example?`: `(block (send nil? #Examples.all ...) ...)`
pub fn example(l: &Language, node: &Node) -> bool {
    plain_block_call(node).is_some_and(|c| c.receiver().is_none() && l.example(method_name(&c)))
}

/// `hook?`: `(any_block (send nil? #Hooks.all ...) ...)`
pub fn hook(l: &Language, node: &Node) -> bool {
    any_block_call(node).is_some_and(|c| c.receiver().is_none() && l.hook(method_name(&c)))
}

/// `let?`: `{(block (send nil? #Helpers.all ...) ...) (send nil? #Helpers.all _ block_pass)}`
pub fn let_(l: &Language, node: &Node) -> bool {
    let Some(call) = node.as_call_node() else { return false };
    if call.receiver().is_some() {
        return false;
    }
    // Helpers is asked once the node's type and arity fit: a plain block, or a send of two
    // arguments (the block_pass is checked after it)
    let args = call.arguments().map_or(0, |a| a.arguments().len());
    match call.block() {
        Some(b) if b.as_block_node().is_some() => is_plain(&b.as_block_node().unwrap()) && l.helper(method_name(&call)),
        Some(_) => args == 1 && l.helper(method_name(&call)),
        None => {
            if args == 2 {
                l.helper(method_name(&call));
            }
            false
        }
    }
}

/// `include?`: `{(block (send nil? #Includes.all ...) ...) (send nil? #Includes.all ...)}`
pub fn include_(l: &Language, node: &Node) -> bool {
    let Some(call) = node.as_call_node() else { return false };
    // a numblock / itblock is neither a `block` nor a `send`: nothing is asked
    call.receiver().is_none() && block_of(&call).is_none_or(|b| is_plain(&b)) && l.include(method_name(&call))
}

/// `subject?`: `(block (send nil? #Subjects.all ...) ...)`
pub fn subject(l: &Language, node: &Node) -> bool {
    plain_block_call(node).is_some_and(|c| c.receiver().is_none() && l.subject(method_name(&c)))
}

/// ExampleGroup#scope_change?: `(block {(send #rspec? {#SharedGroups.all #ExampleGroups.all} ...)
/// (send nil? #Includes.all ...)} ...)`
pub fn scope_change(l: &Language, node: &Node) -> bool {
    plain_block_call(node).is_some_and(|c| {
        let n = method_name(&c);
        (rspec_recv(&c) && (l.shared_group(n) || l.example_group(n))) || (c.receiver().is_none() && l.include(n))
    })
}

/// ExampleGroup#find_all_in_scope: nodes below `group` (not itself) matching `pred`, not looking
/// inside matches, scope changes or examples.
pub fn find_all_in_scope<'pr>(
    l: &Language,
    group: &Node<'pr>,
    pred: fn(&Language, &Node) -> bool,
) -> Vec<Node<'pr>> {
    struct V<'l, 'pr> {
        l: &'l Language,
        pred: fn(&Language, &Node) -> bool,
        out: Vec<Node<'pr>>,
        root: (usize, usize),
    }
    impl<'pr> Visit<'pr> for V<'_, 'pr> {
        fn visit_call_node(&mut self, node: &CallNode<'pr>) {
            let n = node.as_node();
            let loc = n.location();
            if (loc.start_offset(), loc.end_offset()) != self.root {
                if (self.pred)(self.l, &n) {
                    self.out.push(n);
                    return;
                }
                if scope_change(self.l, &n) || example(self.l, &n) {
                    return;
                }
            }
            ruby_prism::visit_call_node(self, node);
        }
    }
    let loc = group.location();
    let mut v = V { l, pred, out: Vec::new(), root: (loc.start_offset(), loc.end_offset()) };
    v.visit(group);
    v.out
}

/// `find_all_in_scope(group, :let?)`. The group block's first child is its send, which `let?`'s
/// `(send nil? #Helpers.all _ block_pass)` asks Helpers of when it has two arguments
/// (`context "x", :meta do`).
pub fn lets_in_scope<'pr>(l: &Language, group: &Node<'pr>) -> Vec<Node<'pr>> {
    if let Some(c) = any_block_call(group)
        && c.receiver().is_none()
        && send_args(&c).len() == 2
    {
        l.helper(method_name(&c));
    }
    find_all_in_scope(l, group, let_)
}

/// The statements of a parser body: a `begin`'s children, else the body itself (nothing if empty).
pub fn body_children<'pr>(body: Option<Node<'pr>>) -> Vec<Node<'pr>> {
    match body {
        None => Vec::new(),
        Some(b) => match b.as_statements_node() {
            Some(s) => s.body().iter().collect(),
            None => vec![b],
        },
    }
}

/// `body.child_nodes` of a group body that is a single statement (no `begin`) are that
/// statement's parts, which RuboCop still asks `let?` of. None of them is a `let` of the group,
/// but a nil Helpers list raises there.
// ponytail: a `let` passed as an argument (`foo(let(:a) { 1 })`) is not reported as one.
pub fn ask_let_of_parts(l: &Language, body: Option<Node>) {
    let Some(stmt) = parser_body(body) else { return };
    // a block statement's send (not in child_nodes): `(send nil? #Helpers.all _ block_pass)`
    // asks of a send with two arguments
    if let Some(c) = any_block_call(&stmt)
        && c.receiver().is_none()
        && send_args(&c).len() == 2
    {
        l.helper(method_name(&c));
    }
    child_nodes(&stmt).iter().for_each(|n| _ = let_(l, n));
}

/// Whether a block body is parser's `begin` (two or more statements).
pub fn is_begin_body(body: &Option<Node>) -> bool {
    body.as_ref().and_then(|b| b.as_statements_node()).is_some_and(|s| s.body().len() > 1)
}

/// Parser's statement list the node at `ancestors` sits in: (siblings, index) when its parent is a
/// `begin` (2+ statements in a body, or a multi-statement program).
pub fn begin_siblings<'pr>(ancestors: &[Node<'pr>], node: &Node) -> Option<(Vec<Node<'pr>>, usize)> {
    let parent = ancestors.last()?.as_statements_node()?;
    let items: Vec<Node> = parent.body().iter().collect();
    if items.len() < 2 {
        return None;
    }
    let start = node.location().start_offset();
    let i = items.iter().position(|n| n.location().start_offset() == start)?;
    Some((items, i))
}

/// `node.loc.end` of a parser block (`}` / `end`) or send (`)`), if any.
pub fn loc_end<'pr>(node: &Node<'pr>) -> Option<ruby_prism::Location<'pr>> {
    let call = node.as_call_node()?;
    match block_of(&call) {
        Some(b) => Some(b.closing_loc()),
        None => call.closing_loc(),
    }
}

/// FinalEndLocation#final_end_location: `loc.end` (the node's end without one), or the heredoc
/// terminator below it (the lowest line wins, `loc.end` on a tie), as a byte range.
pub fn final_end_location(node: &Node) -> (usize, usize) {
    let node_end = node_range(node).1;
    let mut best = loc_end(node).map_or((node_end, node_end), |end| (end.start_offset(), end.end_offset()));
    let mut best_start = best.0;
    for (s, e) in heredoc_ends(node) {
        if s > best_start {
            // Ranges on later lines start later; a heredoc terminator never shares `end`'s line.
            best = (s, e);
            best_start = s;
        }
    }
    best
}

/// `loc.heredoc_end` ranges of the heredocs in `node` (terminator line, indentation included,
/// newline excluded), in visit order.
pub fn heredoc_ends(node: &Node) -> Vec<(usize, usize)> {
    struct V(Vec<(usize, usize)>);
    impl V {
        fn closing(&mut self, opening: Option<ruby_prism::Location>, closing: Option<ruby_prism::Location>) {
            if let (Some(o), Some(c)) = (opening, closing)
                && o.as_slice().starts_with(b"<<")
            {
                let s = c.as_slice();
                let trim = if s.ends_with(b"\r\n") {
                    2
                } else {
                    usize::from(s.ends_with(b"\n"))
                };
                self.0.push((c.start_offset(), c.end_offset() - trim));
            }
        }
    }
    impl<'pr> Visit<'pr> for V {
        fn visit_string_node(&mut self, n: &ruby_prism::StringNode<'pr>) {
            self.closing(n.opening_loc(), n.closing_loc());
        }
        fn visit_interpolated_string_node(&mut self, n: &ruby_prism::InterpolatedStringNode<'pr>) {
            self.closing(n.opening_loc(), n.closing_loc());
            ruby_prism::visit_interpolated_string_node(self, n);
        }
        fn visit_x_string_node(&mut self, n: &ruby_prism::XStringNode<'pr>) {
            self.closing(Some(n.opening_loc()), Some(n.closing_loc()));
        }
        fn visit_interpolated_x_string_node(&mut self, n: &ruby_prism::InterpolatedXStringNode<'pr>) {
            self.closing(Some(n.opening_loc()), Some(n.closing_loc()));
            ruby_prism::visit_interpolated_x_string_node(self, n);
        }
    }
    let mut v = V(Vec::new());
    v.visit(node);
    v.0
}

/// String#blank? (RuboCop's core extension): empty or only whitespace / NUL.
pub fn blank(s: &str) -> bool {
    s.bytes().all(|b| b" \t\n\x0b\x0c\r\0".contains(&b))
}

/// EmptyLineSeparation#missing_separating_line: the offending range (the content of the line with
/// the final end, or of the last `rubocop:enable` directive line after it) when the line after
/// `node` and its trailing comment lines is not blank.
pub fn missing_separating_line(src: &crate::source::Source, node: &Node) -> Option<(usize, usize)> {
    let final_end_line = src.line_of(final_end_location(node).0);
    let mut line = final_end_line;
    let mut enable_line = None;
    while let Some(c) = src.comment_on_line(line + 1) {
        line += 1;
        if crate::directives::parse(src.slice(c.start, c.end)).is_some_and(|d| d.enabled()) {
            enable_line = Some(line);
        }
    }
    // `processed_source[line].blank?` (nil past the last line is blank too)
    if src.lines.get(line).is_none_or(|t| blank(t)) {
        return None;
    }
    Some(offending_loc(src, enable_line.unwrap_or(final_end_line)))
}

/// EmptyLineSeparation#offending_loc: the line's content after its indentation.
fn offending_loc(src: &crate::source::Source, line: usize) -> (usize, usize) {
    let start = src.line_start(line);
    let text = src.lines[line - 1];
    let content = text.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '\0');
    (start + (text.len() - content.len()), start + text.len())
}

/// EmptyLineSeparation#last_child?: no parser `begin` parent, or the last statement in it.
pub fn last_child(ancestors: &[Node], node: &Node) -> bool {
    match begin_siblings(ancestors, node) {
        None => true,
        Some((items, i)) => i + 1 == items.len(),
    }
}

/// EmptyLineSeparation#missing_separating_line_offense for `node` (the visited node, whose Prism
/// ancestors are `cx.ancestors`).
pub fn separating_line_offense(cx: &mut Cx, node: &Node, msg: impl FnOnce() -> String) {
    if last_child(cx.ancestors, node) {
        return;
    }
    if let Some((s, e)) = missing_separating_line(cx.src, node) {
        cx.add_fix(s, e, msg(), |c| c.insert_after(e, e, "\n"));
    }
}

/// `processed_source.ast_with_comments[node].first`: start of the first comment parser's
/// Comment::Associator gives the node spanning `start..end` (a statement, block or send).
pub fn first_comment(src: &crate::source::Source, program: &Node, start: usize, end: usize) -> Option<usize> {
    let mut a =
        helpers::comment_association::Associator::new(src, helpers::comment_association::skipped_directives(src));
    a.visit(program);
    a.comments_of(start, end).next().map(|c| c.start)
}

/// `buffer.line_range(line)`: the line without its newline (1-based).
pub fn line_range(src: &crate::source::Source, line: usize) -> (usize, usize) {
    let s = src.line_start(line);
    (s, s + src.lines.get(line - 1).map_or(0, |l| l.len()))
}

/// CommentsHelp#source_range_with_comment: from the line of the node's first associated comment
/// (else the node's own first line) to the end of its final end line.
pub fn range_with_comment(src: &crate::source::Source, program: &Node, node: &Node) -> (usize, usize) {
    let loc = node.location();
    let first = first_comment(src, program, loc.start_offset(), loc.end_offset()).unwrap_or(loc.start_offset());
    let (end, _) = final_end_location(node);
    (line_range(src, src.line_of(first)).0, line_range(src, src.line_of(end)).1)
}

/// RuboCop::RSpec::Corrector::MoveNode: the edits that move `node` before or after `other`.
pub struct MoveNode {
    /// (range, text, insert after) of the insertion, then the removed range.
    insert: (usize, usize, String, bool),
    remove: (usize, usize),
}

impl MoveNode {
    /// `move_before(other)` (`after` false) or `move_after(other)`.
    pub fn new(src: &crate::source::Source, program: &Node, node: &Node, other: &Node, after: bool) -> Self {
        let (s, e) = range_with_comment(src, program, node);
        let text = src.slice(s, e);
        let remove = helpers::whole_lines::range_by_whole_lines(src.text, s, e, true);
        let insert = if after {
            let (oe, _) = final_end_location(other);
            let (ls, le) = line_range(src, src.line_of(oe));
            (ls, le, format!("\n{text}"), true)
        } else {
            let (ls, le) = line_range(src, src.line_of(other.location().start_offset()));
            (ls, le, format!("{text}\n"), false)
        };
        MoveNode { insert, remove }
    }

    pub fn apply(&self, c: &mut Corrector) {
        let (s, e, ref text, after) = self.insert;
        if after {
            c.insert_after(s, e, text);
        } else {
            c.insert_before(s, e, text);
        }
        c.remove(self.remove.0, self.remove.1);
    }
}

/// InsideExampleGroup#inside_example_group?: the top-level statement holding the node (or the
/// node itself at the top) is a spec group.
pub fn inside_example_group(l: &Language, ancestors: &[Node], node: &Node) -> bool {
    // Prism: [ProgramNode, StatementsNode, <top-level statement>, ...]
    let top = ancestors.get(2).unwrap_or(node);
    spec_group(l, top)
}

/// inside_example_scope? (RSpec/ExpectOutput, RSpecRails/Timecop): the nearest example group,
/// example or hook around the node is an example or a hook that runs per example.
pub fn inside_example_scope(l: &Language, ancestors: &[Node]) -> bool {
    for a in ancestors.iter().rev() {
        if example_group(l, a) {
            return false;
        }
        if example(l, a) {
            return true;
        }
        if hook(l, a) {
            return hook_scope(&a.as_call_node().unwrap()) == Some("each");
        }
    }
    false
}

/// TopLevelGroup#top_level_nodes of the program: its statements, or the body of a lone
/// class/module (recursively).
pub fn top_level_nodes<'pr>(program: &Node<'pr>) -> Vec<Node<'pr>> {
    fn of<'pr>(node: Option<Node<'pr>>) -> Vec<Node<'pr>> {
        let Some(node) = node else { return Vec::new() };
        if let Some(s) = node.as_statements_node() {
            let items: Vec<Node> = s.body().iter().collect();
            return if items.len() == 1 { of(items.into_iter().next()) } else { items };
        }
        if let Some(m) = node.as_module_node() {
            return of(m.body());
        }
        if let Some(c) = node.as_class_node() {
            return of(c.body());
        }
        vec![node]
    }
    of(program.as_program_node().map(|p| p.statements().as_node()))
}

/// TopLevelGroup#top_level_groups: the top-level nodes that are spec groups.
pub fn top_level_groups<'pr>(l: &Language, program: &Node<'pr>) -> Vec<Node<'pr>> {
    top_level_nodes(program).into_iter().filter(|n| spec_group(l, n)).collect()
}

/// TopLevelGroup#on_new_investigation: each top-level group in order, with `example_group?` asked
/// of it before the cop's hooks run for it (on_top_level_example_group when true, then
/// on_top_level_group), whatever hooks the cop has. A nil `ExampleGroups` list so raises at the
/// first group that is no regular example group, after the offenses of the groups before it.
pub fn each_top_level_group<'pr>(l: &Language, program: &Node<'pr>, mut f: impl FnMut(&[Node<'pr>], &Node<'pr>, bool)) {
    let groups = top_level_groups(l, program);
    for group in &groups {
        let example_group = example_group(l, group);
        f(&groups, group, example_group);
    }
}

/// Metadata#on_block for a visited node: the metadata argument lists of `RSpec.configure` hooks
/// (`config.before(:each, ...)`) and of example/group/hook blocks, in RuboCop's order.
pub fn metadata_lists<'pr>(l: &Language, node: &Node<'pr>) -> Vec<(CallNode<'pr>, Vec<Node<'pr>>)> {
    let mut out = Vec::new();
    let Some(call) = plain_block_call(node) else { return out };
    // rspec_configure: (block (send #rspec? :configure) (args (arg $_)) ...)
    if rspec_recv(&call) && method_name(&call) == "configure" && call.arguments().is_none() {
        let block = block_of(&call).unwrap();
        let params = block.parameters().and_then(|p| p.as_block_parameters_node());
        let var = params
            .filter(|p| p.locals().is_empty())
            .and_then(|p| p.parameters())
            .filter(|p| {
                p.requireds().len() == 1
                    && p.optionals().is_empty()
                    && p.rest().is_none()
                    && p.posts().is_empty()
                    && p.keywords().is_empty()
                    && p.keyword_rest().is_none()
                    && p.block().is_none()
            })
            .and_then(|p| p.requireds().iter().next())
            .and_then(|r| r.as_required_parameter_node())
            .map(|r| r.name().as_slice().to_vec());
        if let Some(var) = var {
            struct V<'a, 'pr> {
                l: &'a Language,
                var: &'a [u8],
                out: &'a mut Vec<(CallNode<'pr>, Vec<Node<'pr>>)>,
            }
            impl<'pr> Visit<'pr> for V<'_, 'pr> {
                fn visit_call_node(&mut self, n: &CallNode<'pr>) {
                    // (send (lvar %) #Hooks.all _ $...): the arity (an argument for `_`) is
                    // checked before Hooks is asked
                    let args = send_args(n);
                    if !is_csend(n)
                        && !args.is_empty()
                        && n.receiver()
                            .and_then(|r| r.as_local_variable_read_node())
                            .is_some_and(|r| r.name().as_slice() == self.var)
                        && self.l.hook(method_name(n))
                    {
                        self.out.push((n.as_node().as_call_node().unwrap(), args.into_iter().skip(1).collect()));
                    }
                    ruby_prism::visit_call_node(self, n);
                }
            }
            V { l, var: &var, out: &mut out }.visit(node);
        }
    }
    // rspec_metadata: (block (send #rspec? {#Examples.all #ExampleGroups.all #SharedGroups.all
    // #Hooks.all} _ $...) ...)
    // NodePattern checks the arity (an argument for `_`) before it calls the predicates.
    let n = method_name(&call);
    let args = send_args(&call);
    if !args.is_empty() && rspec_recv(&call) && (l.example(n) || l.example_group(n) || l.shared_group(n) || l.hook(n)) {
        out.push((call, args.into_iter().skip(1).collect()));
    }
    out
}

/// Metadata#remove_with_preceding_comma's range: the node with the whitespace before it (line
/// breaks and the spaces before them included) and the comma before that.
pub fn with_preceding_comma(src: &str, start: usize, end: usize) -> (usize, usize) {
    use helpers::range_help::{Side, Surrounding, range_with_surrounding_space};
    let opts = Surrounding { side: Side::Left, whitespace: true, ..Default::default() };
    let (s, e) = range_with_surrounding_space(src, start, end, opts);
    helpers::rails::range_with_surrounding_comma(src, s, e, true, false)
}

/// Metadata#on_metadata_arguments: (leading arguments, trailing hash).
pub fn split_metadata<'a, 'pr>(args: &'a [Node<'pr>]) -> (&'a [Node<'pr>], Option<&'a Node<'pr>>) {
    match args.last() {
        Some(h) if h.as_hash_node().is_some() || h.as_keyword_hash_node().is_some() => {
            (&args[..args.len() - 1], Some(h))
        }
        _ => (args, None),
    }
}


/// RuboCop::RSpec::Node#recursive_literal_or_const?
pub fn recursive_literal_or_const(node: &Node) -> bool {
    let all = |items: &mut dyn Iterator<Item = Node>| {
        for n in items {
            if !recursive_literal_or_const(&n) {
                return false;
            }
        }
        true
    };
    match node {
        Node::ArrayNode { .. } => all(&mut node.as_array_node().unwrap().elements().iter()),
        Node::HashNode { .. } => all(&mut node.as_hash_node().unwrap().elements().iter()),
        Node::KeywordHashNode { .. } => all(&mut node.as_keyword_hash_node().unwrap().elements().iter()),
        Node::AssocNode { .. } => {
            let a = node.as_assoc_node().unwrap();
            recursive_literal_or_const(&a.key()) && recursive_literal_or_const(&a.value())
        }
        Node::RangeNode { .. } => {
            let r = node.as_range_node().unwrap();
            r.left().is_none_or(|n| recursive_literal_or_const(&n)) && r.right().is_none_or(|n| recursive_literal_or_const(&n))
        }
        Node::ParenthesesNode { .. } => {
            begin_children(node).is_some_and(|cs| cs.iter().all(|c| recursive_literal_or_const(c)))
        }
        // dstr, xstr, dsym, regexp: composite, children recursively (`#{...}` is a `begin`)
        Node::InterpolatedStringNode { .. } => {
            all(&mut node.as_interpolated_string_node().unwrap().parts().iter())
        }
        Node::InterpolatedSymbolNode { .. } => {
            all(&mut node.as_interpolated_symbol_node().unwrap().parts().iter())
        }
        Node::InterpolatedRegularExpressionNode { .. } => {
            all(&mut node.as_interpolated_regular_expression_node().unwrap().parts().iter())
        }
        Node::InterpolatedXStringNode { .. } => {
            all(&mut node.as_interpolated_x_string_node().unwrap().parts().iter())
        }
        Node::EmbeddedStatementsNode { .. } => node
            .as_embedded_statements_node()
            .unwrap()
            .statements()
            .is_none_or(|s| s.body().iter().all(|n| recursive_literal_or_const(&n))),
        Node::EmbeddedVariableNode { .. } => false,
        Node::StringNode { .. } | Node::XStringNode { .. } => true,
        Node::ConstantReadNode { .. } | Node::ConstantPathNode { .. } => true,
        _ => helpers::literal_node::literal(node),
    }
}
