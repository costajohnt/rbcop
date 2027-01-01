//! rubocop-discourse 4.6.0's shared shapes: the parser `send` a cop's on_send sees, constant and
//! symbol patterns, top-level blocks, and the `Service::Base` include the service cops look for.

use crate::helpers::node_types::{plain_block_params, range};
use crate::helpers::parser_parent::is_top_const;
use crate::helpers::rspec;
use crate::prelude::*;
use ruby_prism::{CallNode, ClassNode, Location};
use std::sync::Arc;

pub use crate::helpers::rspec::SEND_KINDS;

/// A parser `send`/`csend` without the literal block around it. An op-assign (`a.b ||= 1`) and an
/// assignment target (`a.b, c = 1`) hold one too, which Prism has no CallNode for.
pub struct Send<'pr> {
    pub receiver: Option<Node<'pr>>,
    pub name: Vec<u8>,
    pub args: Vec<Node<'pr>>,
    pub range: (usize, usize),
    pub selector: (usize, usize),
}

impl Send<'_> {
    pub fn is(&self, names: &[&str]) -> bool {
        names.iter().any(|n| n.as_bytes() == self.name)
    }

    /// `(send nil? ...)`
    pub fn bare(&self) -> bool {
        self.receiver.is_none()
    }

    /// `(send (const nil? :Name) ...)`
    pub fn on_const(&self, name: &str) -> bool {
        self.receiver.as_ref().is_some_and(|r| is_bare_const(r, name))
    }
}

/// The parser send of a node in [`SEND_KINDS`], `&.` or not.
pub fn any_send<'pr>(node: &Node<'pr>) -> Option<Send<'pr>> {
    let span = |l: Option<Location>, or: usize| l.map_or((or, or), |l| (l.start_offset(), l.end_offset()));
    if let Some(call) = node.as_call_node() {
        let range = send_range(&call);
        return Some(Send {
            receiver: call.receiver(),
            name: call.name().as_slice().to_vec(),
            args: send_args(&call),
            range,
            selector: span(call.message_loc(), range.1),
        });
    }
    let start = node.location().start_offset();
    macro_rules! attribute {
        ($n:expr) => {{
            let n = $n;
            let selector = span(n.message_loc(), node.location().end_offset());
            (n.receiver(), n.read_name().as_slice().to_vec(), Vec::new(), (start, selector.1), selector)
        }};
    }
    macro_rules! index {
        ($n:expr) => {{
            let n = $n;
            let args = n.arguments().map(|a| a.arguments().iter().collect()).unwrap_or_default();
            let end = n.closing_loc().end_offset();
            (n.receiver(), b"[]".to_vec(), args, (start, end), (n.opening_loc().start_offset(), end))
        }};
    }
    let (receiver, name, args, range, selector) = match node {
        Node::CallOperatorWriteNode { .. } => attribute!(node.as_call_operator_write_node().unwrap()),
        Node::CallOrWriteNode { .. } => attribute!(node.as_call_or_write_node().unwrap()),
        Node::CallAndWriteNode { .. } => attribute!(node.as_call_and_write_node().unwrap()),
        Node::IndexOperatorWriteNode { .. } => index!(node.as_index_operator_write_node().unwrap()),
        Node::IndexOrWriteNode { .. } => index!(node.as_index_or_write_node().unwrap()),
        Node::IndexAndWriteNode { .. } => index!(node.as_index_and_write_node().unwrap()),
        Node::CallTargetNode { .. } => {
            let n = node.as_call_target_node().unwrap();
            let m = n.message_loc();
            (Some(n.receiver()), n.name().as_slice().to_vec(), Vec::new(), range(node), (m.start_offset(), m.end_offset()))
        }
        Node::IndexTargetNode { .. } => {
            let n = node.as_index_target_node().unwrap();
            let args = n.arguments().map(|a| a.arguments().iter().collect()).unwrap_or_default();
            let (s, e) = range(node);
            (Some(n.receiver()), b"[]=".to_vec(), args, (s, e), (n.opening_loc().start_offset(), e))
        }
        _ => return None,
    };
    Some(Send { receiver, name, args, range, selector })
}

/// What on_send gets for a visited node of [`SEND_KINDS`]: nothing for `&.`.
pub fn on_send<'pr>(cx: &Cx<'_, 'pr>, node: &Node<'pr>) -> Option<Send<'pr>> {
    rspec::on_send(cx.ancestors, node).then(|| any_send(node)).flatten()
}

/// `(const nil? :Name)`
pub fn is_bare_const(node: &Node, name: &str) -> bool {
    node.as_constant_read_node().is_some_and(|c| c.name().as_slice() == name.as_bytes())
}

/// The scope of `(const <scope> :Name)`, for a constant with a scope other than `::`.
pub fn const_scope<'pr>(node: &Node<'pr>, name: &str) -> Option<Node<'pr>> {
    let p = node.as_constant_path_node()?;
    if p.name()?.as_slice() != name.as_bytes() {
        return None;
    }
    p.parent()
}

/// `(const (const {nil? cbase} :Outer) :Inner)`
pub fn is_const_in(node: &Node, outer: &str, inner: &str) -> bool {
    const_scope(node, inner).is_some_and(|s| is_top_const(&s, outer))
}

/// The last name of a parser `const`: `(const _ $_)`.
pub fn const_short_name(node: &Node) -> Option<String> {
    let name = match (node.as_constant_read_node(), node.as_constant_path_node()) {
        (Some(c), _) => c.name(),
        (_, Some(p)) => p.name()?,
        _ => return None,
    };
    Some(String::from_utf8_lossy(name.as_slice()).into_owned())
}

/// Whether the visited constant is the target of `A::B = x` or `A::B ||= x`: part of parser's
/// `casgn`, which is no `const`.
pub fn is_assigned_const(ancestors: &[Node], node: &Node) -> bool {
    node.as_constant_path_node().is_some()
        && ancestors.last().is_some_and(|p| {
            matches!(
                p,
                Node::ConstantPathWriteNode { .. }
                    | Node::ConstantPathOrWriteNode { .. }
                    | Node::ConstantPathAndWriteNode { .. }
                    | Node::ConstantPathOperatorWriteNode { .. }
            ) && p.location().start_offset() == node.location().start_offset()
        })
}

/// The value of a parser `sym`.
pub fn sym(cx: &Cx, node: &Node) -> Option<String> {
    helpers::graphql::sym_value(node, cx.src.target_ruby)
}

/// `(sym :name)`
pub fn is_sym(cx: &Cx, node: &Node, name: &str) -> bool {
    sym(cx, node).as_deref() == Some(name)
}

/// The pairs of a parser `hash` (`HashNode#pairs`): no `**` elements.
pub fn pairs<'pr>(hash: &Node<'pr>) -> Vec<ruby_prism::AssocNode<'pr>> {
    helpers::rails::hash_elements(hash).unwrap_or_default().iter().filter_map(|e| e.as_assoc_node()).collect()
}

/// `(pair (sym :key) (sym :value))`
pub fn is_sym_pair(cx: &Cx, pair: &ruby_prism::AssocNode, key: &str, value: &str) -> bool {
    is_sym(cx, &pair.key(), key) && is_sym(cx, &pair.value(), value)
}

/// The plain (not numbered, not `it`) block of a call: parser's `(block (send ...) ...)`.
pub fn plain_block<'pr>(node: &Node<'pr>) -> Option<(CallNode<'pr>, ruby_prism::BlockNode<'pr>)> {
    let call = rspec::plain_block_call(node).filter(|c| !is_csend(c))?;
    let block = rspec::block_of(&call)?;
    Some((call, block))
}

/// `(send {nil? (const nil? :RSpec)} {:describe :context :it} ...)`
pub fn is_describe(call: &CallNode) -> bool {
    matches!(method_name(call), "describe" | "context" | "it")
        && !is_csend(call)
        && call.receiver().is_none_or(|r| is_bare_const(&r, "RSpec"))
}

/// `is_describe` with the arguments `_ (hash (pair (sym :type) (sym :multisite)) ...)`.
pub fn is_multisite_describe(cx: &Cx, call: &CallNode) -> bool {
    let args = send_args(call);
    is_describe(call)
        && args.len() == 2
        && helpers::rails::hash_elements(&args[1])
            .and_then(|e| e.into_iter().next())
            .and_then(|e| e.as_assoc_node())
            .is_some_and(|p| is_sym_pair(cx, &p, "type", "multisite"))
}

/// top_level?: `node.parent&.begin_type? ? node.parent.root? : node.root?`: a statement of the
/// program, or of the parentheses that are the whole program.
pub fn is_top_level(ancestors: &[Node]) -> bool {
    let lone = |n: Option<&Node>| n.and_then(|n| n.as_statements_node()).is_some_and(|s| s.body().len() == 1);
    match ancestors.len() {
        0..=2 => true,
        3 | 4 => {
            lone(ancestors.get(1))
                && ancestors[2].as_parentheses_node().is_some()
                && ancestors.get(3).is_none_or(|s| s.as_statements_node().is_some())
        }
        _ => false,
    }
}

/// `(class _ _ {(begin <PATTERN ...>) <PATTERN ...>})`: a statement of the class body matches. A
/// body with a `rescue` or `ensure` is no `begin`.
pub fn class_body_has(class: &ClassNode, pattern: impl Fn(&Node) -> bool) -> bool {
    let Some(body) = class.body() else { return false };
    let Some(statements) = body.as_statements_node() else { return false };
    let items: Vec<Node> = statements.body().iter().collect();
    if items.iter().any(&pattern) {
        return true;
    }
    // A lone parenthesized statement list is the `begin` itself.
    matches!(items.as_slice(), [one] if one.as_parentheses_node().is_some()
        && rspec::begin_children(one).is_some_and(|c| c.iter().any(&pattern)))
}

/// service_include?: the class body has `include Service::Base`.
pub fn includes_service_base(class: &ClassNode) -> bool {
    class_body_has(class, |n| {
        rspec::nil_send(n, "include").is_some_and(|c| {
            let args = send_args(&c);
            matches!(args.as_slice(), [a] if const_scope(a, "Base").is_some_and(|s| is_bare_const(&s, "Service")))
        })
    })
}

/// The file is a `plugin.rb`: `processed_source.path.split("/").last == "plugin.rb"`.
pub fn in_plugin_rb(cx: &Cx) -> bool {
    cx.src.absolute_path().rsplit('/').next() == Some("plugin.rb")
}

/// `each_ancestor.detect { class_type? || module_type? }`
pub fn inside_namespace(ancestors: &[Node]) -> bool {
    ancestors.iter().any(|a| a.as_class_node().is_some() || a.as_module_node().is_some())
}

/// `String#blank?` as the gem's cops call it. The gem loads ActiveSupport's, which matches
/// `[[:space:]]*`: Unicode white space, and unlike RuboCop's own not NUL.
pub fn blank(line: &str) -> bool {
    line.chars().all(char::is_whitespace)
}

/// `processed_source[line].blank?` for the line after the 1-based `line` (nil past the end is blank).
pub fn blank_after(cx: &Cx, line: usize) -> bool {
    cx.src.lines.get(line).is_none_or(|l| blank(l))
}

/// The `{`/`do` and `}`/`end` of a parser `block`: a call, `super` or lambda literal with ordinary
/// parameters.
pub fn block_delimiters<'pr>(node: &Node<'pr>) -> Option<(Location<'pr>, Location<'pr>)> {
    if let Some(l) = node.as_lambda_node() {
        return plain_block_params(l.parameters()).then(|| (l.opening_loc(), l.closing_loc()));
    }
    let b = helpers::node_types::literal_block(node).filter(|b| plain_block_params(b.parameters()))?;
    Some((b.opening_loc(), b.closing_loc()))
}

/// BlockNode#single_line? of a parser `block`: its delimiters share a line.
pub fn is_single_line_block(cx: &Cx, node: &Node) -> bool {
    block_delimiters(node).is_some_and(|(open, close)| {
        cx.src.line_of(open.start_offset()) == cx.src.line_of(close.start_offset())
    })
}

/// The children of the visited node's parser parent when that is a `begin`, and the node's index:
/// a list of two or more statements (not directly under a plain `begin ... end`, a `kwbegin`), or
/// parentheses.
pub fn begin_siblings<'pr>(ancestors: &[Node<'pr>], node: &Node) -> Option<(Vec<Node<'pr>>, usize)> {
    let list = ancestors.last()?.as_statements_node()?;
    let items: Vec<Node> = list.body().iter().collect();
    let owner = ancestors.len().checked_sub(2).map(|i| &ancestors[i]);
    let parentheses = owner.is_some_and(|o| o.as_parentheses_node().is_some());
    let kwbegin = owner.and_then(|o| o.as_begin_node()).is_some_and(|b| {
        b.begin_keyword_loc().is_some() && b.rescue_clause().is_none() && b.ensure_clause().is_none() && b.else_clause().is_none()
    });
    if (items.len() < 2 && !parentheses) || kwbegin {
        return None;
    }
    let at = node.location().start_offset();
    let i = items.iter().position(|n| n.location().start_offset() == at)?;
    Some((items, i))
}

/// The `RSpec: Language` the gem's two RSpec::Base cops read. Their base class sets it from
/// `config['RSpec']['Language']` in on_new_investigation; without rubocop-rspec's configuration
/// that raises, and then so does every look at one of its lists.
pub fn language(cx: &Cx) -> Arc<rspec::Language> {
    if cx.config.hash.map("RSpec").is_none() {
        return Arc::new(rspec::Language::default());
    }
    rspec::lang(cx)
}

/// RSpec::Base#on_new_investigation, for a cop visiting the program node: its error has no location.
pub fn on_new_investigation(cx: &Cx) {
    if cx.config.hash.map("RSpec").is_none() {
        crate::runner::cop_error_at(cx.cop, cx.src, None);
    }
}

/// The files RequestSpecStructure#external_dependency_checksum hashes the paths of, for the result
/// cache key: `Dir.glob("{,plugins/*/}app/controllers/**/*_controller.rb")`.
pub fn controller_paths(root: &std::path::Path) -> Vec<String> {
    fn visible(dir: &std::path::Path) -> Vec<std::fs::DirEntry> {
        let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
        entries.filter(|e| !e.file_name().as_encoded_bytes().starts_with(b".")).collect()
    }
    let mut dirs = vec![root.join("app/controllers")];
    dirs.extend(visible(&root.join("plugins")).iter().map(|p| p.path().join("app/controllers")));
    let mut out = Vec::new();
    while let Some(dir) = dirs.pop() {
        for e in visible(&dir) {
            // `**/` follows no symlink; file_type does not either.
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                dirs.push(e.path());
            } else if e.file_name().as_encoded_bytes().ends_with(b"_controller.rb") {
                out.push(e.path().to_string_lossy().into_owned());
            }
        }
    }
    out.sort();
    out
}
