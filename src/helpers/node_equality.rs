//! rubocop-ast structural node equality (`node1 == node2`, `Set#add?`, `uniq`, `include?`): the
//! parser-gem trees of the two nodes (type and children, so literals compare by value), from the
//! node of `Source::root` at each range.

use crate::helpers::parser_sexp::{hash_sexp, key_sexp, Numbers};
use crate::source::Source;
use ruby_prism::Node;
use crate::config::FnvBuild;
use std::collections::HashMap;

/// Every node of `root` by range: the outermost one, past the Prism-only Program and Arguments
/// wrappers (a parser `begin` of several statements is the StatementsNode).
pub(crate) fn index(root: &Node) -> HashMap<(usize, usize), Node<'static>, FnvBuild> {
    use ruby_prism::Visit;
    struct Index<'pr>(HashMap<(usize, usize), Node<'pr>, FnvBuild>);
    impl<'pr> Index<'pr> {
        fn add(&mut self, node: Node<'pr>) {
            if !matches!(node, Node::ProgramNode { .. } | Node::ArgumentsNode { .. }) {
                let l = node.location();
                self.0.entry((l.start_offset(), l.end_offset())).or_insert(node);
            }
        }
    }
    impl<'pr> Visit<'pr> for Index<'pr> {
        fn visit_branch_node_enter(&mut self, node: Node<'pr>) {
            self.add(node);
        }
        fn visit_leaf_node_enter(&mut self, node: Node<'pr>) {
            self.add(node);
        }
        // A body reached through its parent's StatementsNode field skips the enter hooks above;
        // with several statements it is parser's `begin` and has a range of its own (#818).
        fn visit_statements_node(&mut self, node: &ruby_prism::StatementsNode<'pr>) {
            if node.body().len() > 1 {
                self.add(node.as_node());
            }
            ruby_prism::visit_statements_node(self, node);
        }
    }
    let mut ix = Index(HashMap::default());
    ix.visit(root);
    // SAFETY: only the lifetime changes. The map lives in the Source that holds `root`, so it
    // never outlives the parse, and Source::node_at hands its nodes out at the Source's lifetime.
    unsafe {
        std::mem::transmute::<HashMap<(usize, usize), Node<'_>, FnvBuild>, HashMap<(usize, usize), Node<'static>, FnvBuild>>(
            ix.0,
        )
    }
}

/// The parser-gem tree of the node at `range` (with `hash`: and the one its cached hash
/// describes, which below 3.3 can differ), or None when there is no such node or it does not print.
fn tree(src: &Source, range: (usize, usize), hash: bool) -> Option<Vec<String>> {
    let node = src.node_at(range)?;
    // Numeric children compare as Ruby values: `==` (`1i == 1.0i`) or `eql?` (`0.0.eql?(-0.0)`).
    let mut key = vec![key_sexp(node, src, if hash { Numbers::Eql } else { Numbers::Eq })?];
    if hash && src.parser_gem {
        key.push(hash_sexp(node, src)?);
    }
    Some(key)
}

/// A grouping key for `==` (`include?`): equal keys, equal nodes. See `hash_shape` for `uniq` / Set.
pub fn shape(src: &Source, start: usize, end: usize) -> Vec<String> {
    tree(src, (start, end), false).unwrap_or_else(|| tokens(src, start, end))
}

/// A grouping key for `eql?` + `hash` (`uniq`, `Set#add?`, `group_by`, `Array#-`).
pub fn hash_shape(src: &Source, start: usize, end: usize) -> Vec<String> {
    tree(src, (start, end), true).unwrap_or_else(|| tokens(src, start, end))
}

/// Fallback where a range is no node or its tree does not print: the significant token texts,
/// comments and ignorable newlines dropped, statement separators (`;` / newline) unified. Plain
/// `'..'` / `".."` literals without escapes or interpolation compare by value.
/// ponytail: token-based, so `foo()` vs `foo` or escaped vs unescaped spellings of one string count
/// as different although parser builds the same node.
fn tokens(src: &Source, start: usize, end: usize) -> Vec<String> {
    let tokens = src.tokens();
    let first = tokens.partition_point(|t| t.start < start);
    let in_range: Vec<&crate::source::Token> = tokens[first..].iter().take_while(|t| t.end <= end).collect();
    let mut out = significant(src, in_range.iter().copied());
    // A heredoc's body lies after its opening line, outside the node's range, but parser's node
    // includes it: append each body, matched to its opener by order on that line.
    for opener in in_range.iter().filter(|t| t.kind == crate::token_kind::PM_TOKEN_HEREDOC_START) {
        let line = src.line_of(opener.start);
        let line_from = tokens.partition_point(|t| t.start < src.line_start(line));
        let nth = tokens[line_from..opener_index(tokens, opener)]
            .iter()
            .filter(|t| t.kind == crate::token_kind::PM_TOKEN_HEREDOC_START && src.line_of(t.start) == line)
            .count();
        if line < src.line_count() {
            let body_from = tokens.partition_point(|t| t.start < src.line_start(line + 1));
            let body = tokens[body_from..].split_inclusive(|t| t.kind == crate::token_kind::PM_TOKEN_HEREDOC_END).nth(nth);
            out.push("<<".to_string());
            out.extend(significant(src, body.unwrap_or_default().iter()));
        }
    }
    out
}

fn opener_index(tokens: &[crate::source::Token], opener: &crate::source::Token) -> usize {
    tokens.partition_point(|t| (t.start, t.end) < (opener.start, opener.end))
}

fn significant<'a>(src: &Source, tokens: impl Iterator<Item = &'a crate::source::Token>) -> Vec<String> {
    let text = |t: &crate::source::Token| &src.text[t.start..t.end];
    let mut out: Vec<String> = Vec::new();
    // A plain quoted string seen so far: (index in `out` of its opening quote, quote).
    let mut open: Option<(usize, &str)> = None;
    for t in tokens {
        if matches!(
            t.kind,
            crate::token_kind::PM_TOKEN_COMMENT
                | crate::token_kind::PM_TOKEN_IGNORED_NEWLINE
                | crate::token_kind::PM_TOKEN_EMBDOC_BEGIN
                | crate::token_kind::PM_TOKEN_EMBDOC_LINE
                | crate::token_kind::PM_TOKEN_EMBDOC_END
                | crate::token_kind::PM_TOKEN_EOF
        ) {
            continue;
        }
        let s = text(t);
        match (t.kind, open) {
            (crate::token_kind::PM_TOKEN_STRING_END, Some((i, q))) if s == q && out.len() <= i + 2 => {
                let value = out.get(i + 1).cloned().unwrap_or_default();
                out.truncate(i);
                out.push(format!("\0str:{value}"));
                open = None;
                continue;
            }
            (crate::token_kind::PM_TOKEN_STRING_CONTENT, Some((i, _))) if out.len() == i + 1 && !s.contains('\\') => {}
            _ => open = None,
        }
        if t.kind == crate::token_kind::PM_TOKEN_STRING_BEGIN && (s == "'" || s == "\"") {
            open = Some((out.len(), s));
        }
        out.push(match t.kind {
            crate::token_kind::PM_TOKEN_NEWLINE | crate::token_kind::PM_TOKEN_NEWLINE_TERMINATOR | crate::token_kind::PM_TOKEN_SEMICOLON => ";".to_string(),
            _ => s.to_string(),
        });
    }
    out
}

/// `node1 == node2` for two byte ranges.
pub fn same(src: &Source, a: (usize, usize), b: (usize, usize)) -> bool {
    equal(src, a, b, false)
}

/// `node1.eql?(node2) && node1.hash == node2.hash` (Set, Hash keys, `uniq`, `Array#-` / `&`).
pub fn same_hash(src: &Source, a: (usize, usize), b: (usize, usize)) -> bool {
    equal(src, a, b, true)
}

/// Whether the `[]` call `node` equals the target of its parent `a[i] op= ..`, `a[i] ||= ..` or
/// `a[i] &&= ..`: `parent.children.first == node`, also true of an equal value (`a[0] += a[0]`).
/// Prism has no node for the target.
pub fn is_compound_assignment_target(src: &Source, parent: &Node, node: &ruby_prism::CallNode) -> bool {
    use crate::prelude::{call_args, is_csend, method_name};
    if method_name(node) != "[]" || is_csend(node) || node.block().is_some() {
        return false;
    }
    let (receiver, arguments, block) = if let Some(n) = parent.as_index_operator_write_node() {
        (n.receiver(), n.arguments(), n.block())
    } else if let Some(n) = parent.as_index_or_write_node() {
        (n.receiver(), n.arguments(), n.block())
    } else if let Some(n) = parent.as_index_and_write_node() {
        (n.receiver(), n.arguments(), n.block())
    } else {
        return false;
    };
    let range = |n: &Node| (n.location().start_offset(), n.location().end_offset());
    let equal = |a: &Node, b: &Node| same(src, range(a), range(b));
    let target: Vec<Node> = arguments.map(|a| a.arguments().iter().collect()).unwrap_or_default();
    let args = call_args(node);
    block.is_none()
        && receiver.zip(node.receiver()).is_some_and(|(a, b)| equal(&a, &b))
        && target.len() == args.len()
        && target.iter().zip(&args).all(|(a, b)| equal(a, b))
}

// No equal-text shortcut: the same text can be different nodes (`__LINE__` on two lines, `x` read
// as a local and sent as a method, a heredoc opener with different bodies).
fn equal(src: &Source, a: (usize, usize), b: (usize, usize), hash: bool) -> bool {
    match (tree(src, a, hash), tree(src, b, hash)) {
        (Some(x), Some(y)) => x == y,
        _ => tokens(src, a.0, a.1) == tokens(src, b.0, b.1),
    }
}
