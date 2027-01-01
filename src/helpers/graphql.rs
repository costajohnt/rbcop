//! rubocop-graphql 1.9.0's shared code (lib/rubocop/graphql): NodePattern, Field and Argument with
//! their Kwargs and Block, DescriptionMethod, SchemaMember, Class#nested? and the SnakeCase
//! refinement.

use crate::prelude::*;
use ruby_prism::{AssocNode, CallNode};

/// `(send nil? :<name> ...)`
pub fn is_bare(call: &CallNode, name: &str) -> bool {
    call.receiver().is_none() && method_name(call) == name
}

/// The value of a parser `sym` node (a `dsym` has none).
pub fn sym_value(node: &Node, target_ruby: f64) -> Option<String> {
    let s = node.as_symbol_node().filter(|_| !is_parser_dsym(node, target_ruby))?;
    Some(String::from_utf8_lossy(s.unescaped()).into_owned())
}

/// The value of a parser `str` node: a string literal that is no `dstr`, or `__FILE__` (both
/// parsers make it a `str` of the file's path).
pub fn str_value(node: &Node, src: &crate::source::Source) -> Option<Vec<u8>> {
    if node.as_source_file_node().is_some() {
        return Some(src.absolute_path().into_bytes());
    }
    let s = node.as_string_node().filter(|_| !is_parser_dstr(node))?;
    Some(s.unescaped().to_vec())
}

/// `(send nil? :<method> (:sym $_) ...)`: the name of a `field` or `argument` definition (a call
/// with a block is the block's send).
pub fn definition_name(call: &CallNode, method: &str, target_ruby: f64) -> Option<String> {
    if !is_bare(call, method) {
        return None;
    }
    sym_value(send_args(call).first()?, target_ruby)
}

/// NodePattern#field_definition?
pub fn field_name(call: &CallNode, target_ruby: f64) -> Option<String> {
    definition_name(call, "field", target_ruby)
}

/// NodePattern#argument?
pub fn argument_name(call: &CallNode, target_ruby: f64) -> Option<String> {
    definition_name(call, "argument", target_ruby)
}

/// Field::Kwargs / Argument::Kwargs: `(send nil? :<method> ... (hash $...))`, the elements of a
/// last-argument hash (empty when the last argument is something else).
pub fn kwargs<'pr>(call: &CallNode<'pr>) -> Vec<Node<'pr>> {
    let Some(last) = send_args(call).pop() else { return Vec::new() };
    if let Some(h) = last.as_keyword_hash_node() {
        return h.elements().iter().collect();
    }
    last.as_hash_node().map_or_else(Vec::new, |h| h.elements().iter().collect())
}

/// `(pair (sym :<key>) ...)`
pub fn is_pair(node: &Node, key: &str, target_ruby: f64) -> bool {
    node.as_assoc_node().is_some_and(|p| sym_value(&p.key(), target_ruby).is_some_and(|k| k == key))
}

/// Kwargs#<key>: the first `<key>:` pair.
pub fn kwarg<'pr>(call: &CallNode<'pr>, key: &str, target_ruby: f64) -> Option<AssocNode<'pr>> {
    kwargs(call).into_iter().find(|n| is_pair(n, key, target_ruby)).and_then(|n| n.as_assoc_node())
}

/// The children of a parser body: a `begin` (several statements, or parentheses) gives its
/// children, any other node itself, none nothing.
pub fn body_children<'pr>(body: Option<Node<'pr>>) -> Vec<Node<'pr>> {
    let Some(body) = body else { return Vec::new() };
    if let Some(s) = body.as_statements_node() {
        let stmts: Vec<Node<'pr>> = s.body().iter().collect();
        if stmts.len() != 1 {
            return stmts;
        }
        return body_children(stmts.into_iter().next());
    }
    if let Some(p) = body.as_parentheses_node() {
        return match p.body() {
            Some(b) if b.as_statements_node().is_some() => b.as_statements_node().unwrap().body().iter().collect(),
            Some(b) => vec![b],
            None => Vec::new(),
        };
    }
    vec![body]
}

/// Field::Block / Argument::Block: `(block (send nil? :<method> ...) (args ...) {(begin $...)|$...})`,
/// the statements of the call's own block.
pub fn block_children<'pr>(call: &CallNode<'pr>) -> Vec<Node<'pr>> {
    match call.block().and_then(|b| b.as_block_node()) {
        Some(b) if helpers::node_types::plain_block_params(b.parameters()) => body_children(b.body()),
        _ => Vec::new(),
    }
}

/// A parser `send` that is not part of a block: a call that is not `&.` and owns no block literal.
fn is_plain_send(node: &Node) -> bool {
    node.as_call_node().is_some_and(|c| !is_csend(&c) && c.block().and_then(|b| b.as_block_node()).is_none())
}

/// DescriptionMethod's `{str|dstr|const|send}`.
fn is_description_string(node: &Node) -> bool {
    matches!(
        node,
        Node::StringNode { .. }
            | Node::InterpolatedStringNode { .. }
            | Node::SourceFileNode { .. }
            | Node::ConstantReadNode { .. }
            | Node::ConstantPathNode { .. }
    ) || is_plain_send(node)
}

/// DescriptionMethod#description_method_call? (`description "..."`) or #description_with_block_arg?
/// (`argument.description = "..."`, `argument.description "..."`).
pub fn is_description_method(node: &Node, with_block_arg: bool) -> bool {
    if !is_plain_send(node) {
        return false;
    }
    let call = node.as_call_node().unwrap();
    let args = send_args(&call);
    let [arg] = args.as_slice() else { return false };
    if !is_description_string(arg) {
        return false;
    }
    match call.receiver() {
        None => method_name(&call) == "description",
        Some(r) => {
            with_block_arg
                && r.as_local_variable_read_node().is_some()
                && matches!(method_name(&call), "description" | "description=")
        }
    }
}

/// Field#description / Argument#description: a positional description (the third argument a
/// `str` or `dstr`), a `description:` keyword, or a `description` call in the block.
pub fn has_description(call: &CallNode, target_ruby: f64) -> bool {
    let positional = send_args(call).get(2).is_some_and(|a| {
        matches!(a, Node::StringNode { .. } | Node::InterpolatedStringNode { .. } | Node::SourceFileNode { .. })
    });
    positional
        || kwarg(call, "description", target_ruby).is_some()
        || block_children(call).iter().any(|n| is_description_method(n, true))
}

/// Ruby's `str.split("_").length`: trailing empty fields are dropped.
pub fn underscore_parts(name: &str) -> usize {
    let parts: Vec<&str> = name.split('_').collect();
    parts.len() - parts.iter().rev().take_while(|p| p.is_empty()).count()
}

/// Ext::SnakeCase `snake_case?`: `/^[\da-z_]+[!?=]?$/` on any line.
pub fn is_snake_case(name: &str) -> bool {
    static RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^[0-9a-z_]+[!?=]?$").unwrap());
    RE.is_match(name)
}

/// Class#nested?: a `class` among the ancestors.
pub fn is_nested_class(ancestors: &[Node]) -> bool {
    ancestors.iter().any(|a| a.as_class_node().is_some())
}

/// `` `(send nil? :<name> ...) ``: a receiverless `name` call anywhere in `node` (itself included).
pub fn contains_bare_call(node: &Node, name: &str) -> bool {
    helpers::thread_safety::each_node(node)
        .iter()
        .any(|n| n.as_call_node().is_some_and(|c| is_bare(&c, name)))
}

/// Every node of `root`'s subtree (itself included) in pre-order, with its ancestors inside the
/// subtree (outermost first; Prism list wrappers such as StatementsNode are left out).
pub fn walk<'pr>(root: &Node<'pr>, f: &mut dyn FnMut(&Node<'pr>, &[Node<'pr>])) {
    struct W<'a, 'pr> {
        stack: Vec<Node<'pr>>,
        f: &'a mut dyn FnMut(&Node<'pr>, &[Node<'pr>]),
    }
    impl<'pr> ruby_prism::Visit<'pr> for W<'_, 'pr> {
        fn visit_branch_node_enter(&mut self, node: Node<'pr>) {
            (self.f)(&node, &self.stack);
            self.stack.push(node);
        }
        fn visit_branch_node_leave(&mut self) {
            self.stack.pop();
        }
        fn visit_leaf_node_enter(&mut self, node: Node<'pr>) {
            (self.f)(&node, &self.stack);
        }
    }
    ruby_prism::Visit::visit(&mut W { stack: Vec::new(), f }, root);
}

/// NodeUniqueness#current_class_full_name: the `class` ancestors' names, nearest first.
pub fn class_full_name(ancestors: &[Node]) -> String {
    let names: Vec<String> = ancestors
        .iter()
        .rev()
        .filter_map(|a| a.as_class_node())
        .map(|c| helpers::const_name::const_name(&c.constant_path()).unwrap_or_default())
        .collect();
    names.join("::")
}

/// The owner of a parser `block` (not numblock/itblock) on the ancestor stack, nearest first.
pub fn block_owners<'a, 'pr>(ancestors: &'a [Node<'pr>]) -> impl Iterator<Item = CallNode<'pr>> + 'a {
    (1..ancestors.len()).rev().filter_map(move |i| {
        let b = ancestors[i].as_block_node()?;
        if !helpers::node_types::plain_block_params(b.parameters()) {
            return None;
        }
        ancestors[i - 1].as_call_node().filter(|c| c.block().is_some_and(|x| x.location().start_offset() == b.location().start_offset()))
    })
}

/// NodePattern#field? on a statement: a `field` definition, bare or with a block; its name and the
/// call.
pub fn field_statement<'pr>(node: &Node<'pr>, target_ruby: f64) -> Option<(String, CallNode<'pr>)> {
    let call = node.as_call_node()?;
    if let Some(b) = call.block().and_then(|b| b.as_block_node())
        && !helpers::node_types::plain_block_params(b.parameters())
    {
        return None;
    }
    Some((field_name(&call, target_ruby)?, call))
}

/// Field::CONFLICT_FIELD_NAMES: graphql-ruby's reserved names, Ruby's keywords and
/// `Object.instance_methods` when the gem loads, one per line, sorted. CI's `fixtures` job checks
/// the file against the gem on the Ruby it runs (scripts/check-graphql-conflict-names.sh).
const CONFLICT_FIELD_NAMES: &str = include_str!("graphql_conflict_names.txt");

/// What `pp` adds to `Object`. rubocop-sorbet loads it, so a run that loads rubocop-sorbet before
/// rubocop-graphql has these names in the set too (`require: pp` loads after the plugins).
const PP_METHODS: &[&str] =
    &["pretty_inspect", "pretty_print", "pretty_print_cycle", "pretty_print_inspect", "pretty_print_instance_variables"];

/// What ActiveSupport's core extensions add to `Object`. rubocop-discourse loads them, so these count
/// when it is loaded before rubocop-graphql.
const ACTIVE_SUPPORT_METHODS: &[&str] = &["blank?", "duplicable?", "presence", "present?"];

/// `CONFLICT_FIELD_NAMES.include?(name)`
pub fn is_conflict_field_name(name: &str) -> bool {
    use crate::helpers::cop_registry::loaded_before;
    CONFLICT_FIELD_NAMES.lines().any(|l| l == name)
        || (PP_METHODS.contains(&name) && loaded_before("rubocop-sorbet", "rubocop-graphql"))
        || (ACTIVE_SUPPORT_METHODS.contains(&name) && loaded_before("rubocop-discourse", "rubocop-graphql"))
}

/// Field#schema_member.body: the statements of the nearest class or module around the field (none
/// outside one).
pub fn schema_member_body<'pr>(ancestors: &[Node<'pr>]) -> Vec<Node<'pr>> {
    for a in ancestors.iter().rev() {
        if let Some(c) = a.as_class_node() {
            return body_children(c.body());
        }
        if let Some(m) = a.as_module_node() {
            return body_children(m.body());
        }
    }
    Vec::new()
}

/// SchemaMember#find_method_definition: the first `def <name>` (no receiver) in the body.
pub fn find_method_definition<'a, 'pr>(body: &'a [Node<'pr>], name: &str) -> Option<&'a Node<'pr>> {
    body.iter().find(|n| n.as_def_node().is_some_and(|d| d.receiver().is_none() && d.name().as_slice() == name.as_bytes()))
}

/// Field#resolver_method_name: the `resolver_method:` symbol, else the field's name.
pub fn resolver_method_name(call: &CallNode, name: &str, target_ruby: f64) -> String {
    resolver_method_option(call, target_ruby).unwrap_or_else(|| name.to_string())
}

/// Kwargs#resolver_method_name: the first `resolver_method: :sym` value.
pub fn resolver_method_option(call: &CallNode, target_ruby: f64) -> Option<String> {
    kwargs(call)
        .iter()
        .filter(|n| is_pair(n, "resolver_method", target_ruby))
        .find_map(|n| sym_value(&n.as_assoc_node().unwrap().value(), target_ruby))
}

/// Sorbet#sorbet_signature: `(block (send nil? :sig) (args) ...)`.
pub fn is_sorbet_signature(node: &Node) -> bool {
    let Some(call) = node.as_call_node() else { return false };
    let Some(b) = call.block().and_then(|b| b.as_block_node()) else { return false };
    let no_params = match b.parameters() {
        None => true,
        Some(p) => p.as_block_parameters_node().is_some_and(|bp| bp.parameters().is_none() && bp.locals().iter().next().is_none()),
    };
    is_bare(&call, "sig") && call_args(&call).is_empty() && no_params
}

/// `node.left_sibling` of every node with a previous statement under `root` (parser `begin`
/// children: a statement list of two or more), keyed by the node's start offset.
pub fn left_siblings<'pr>(root: &Node<'pr>) -> Vec<(usize, Node<'pr>)> {
    struct V<'pr>(Vec<(usize, Node<'pr>)>);
    impl<'pr> ruby_prism::Visit<'pr> for V<'pr> {
        fn visit_statements_node(&mut self, node: &ruby_prism::StatementsNode<'pr>) {
            let mut prev: Option<Node<'pr>> = None;
            for s in node.body().iter() {
                if let Some(p) = prev.take() {
                    self.0.push((s.location().start_offset(), p));
                }
                prev = Some(s);
            }
            ruby_prism::visit_statements_node(self, node);
        }
    }
    let mut v = V(Vec::new());
    ruby_prism::Visit::visit(&mut v, root);
    v.0
}

/// Argument#keyword: `as:` (a symbol, else nil), the name a `loads:` argument arrives as, or the name.
pub fn argument_keyword(call: &CallNode, name: &str, t: f64) -> Option<String> {
    if let Some(as_) = kwarg(call, "as", t) {
        return sym_value(&as_.value(), t);
    }
    if kwarg(call, "loads", t).is_none() {
        return Some(name.to_string());
    }
    if let Some(base) = name.strip_suffix("_id") {
        return Some(base.to_string());
    }
    if let Some(base) = name.strip_suffix("_ids") {
        return Some(if base.is_empty() || base.ends_with('s') { base.to_string() } else { format!("{base}s") });
    }
    Some(name.to_string())
}


/// Heredoc#range_including_heredoc: the node's whole lines (no final newline), down to the
/// terminator of its last heredoc.
pub fn range_including_heredoc(src: &crate::source::Source, node: &Node) -> (usize, usize) {
    let (s, mut e) = helpers::node_types::range(node);
    if let Some(&(_, he)) = helpers::rspec::heredoc_ends(node).iter().max_by_key(|(hs, _)| *hs) {
        e = e.max(he);
    }
    helpers::whole_lines::range_by_whole_lines(src.text, s, e, false)
}

/// SwapRange#declaration: the whole lines of `range` (a node's), down to its last heredoc's
/// terminator line, final newline included.
pub fn declaration(src: &crate::source::Source, node: &Node, range: (usize, usize)) -> (usize, usize) {
    let begin = helpers::whole_lines::range_by_whole_lines(src.text, range.0, range.1, false).0;
    let mut line = src.line_of(range.1);
    for (_, he) in helpers::rspec::heredoc_ends(node) {
        line = line.max(src.line_of(he));
    }
    let ls = src.line_start(line);
    (begin, helpers::whole_lines::range_by_whole_lines(src.text, ls, ls, true).1)
}

/// SwapRange#swap_range: move `current`'s declaration before `previous`'s.
pub fn swap_range(c: &mut Corrector, src: &crate::source::Source, current: (usize, usize), previous: (usize, usize)) {
    c.insert_before(previous.0, previous.1, &src.text[current.0..current.1]);
    c.remove(current.0, current.1);
}

/// CompareOrder#correct_order?: alphabetical, or by the `Order` groups (`everything-else`,
/// `/regexp/` and literal names) first.
pub fn correct_order(cfg: &crate::config::CopConfig, previous: &str, current: &str) -> bool {
    let order = match cfg.get("Order") {
        Some(Value::Seq(items)) => items.iter().filter_map(Value::as_string).collect::<Vec<_>>(),
        _ => return previous <= current,
    };
    let index = |field: &str| {
        let mut everything_else = order.len();
        for (i, item) in order.iter().enumerate() {
            if item == "everything-else" {
                everything_else = i;
            } else if item.len() >= 2 && item.starts_with('/') && item.ends_with('/') {
                if crate::config::value::ruby_regex(&item[1..item.len() - 1]).is_some_and(|r| r.is_match(field)) {
                    return i;
                }
            } else if field == item {
                return i;
            }
        }
        everything_else
    };
    let (p, c) = (index(previous), index(current));
    if p == c { previous <= current } else { p < c }
}

/// `processed_source.ast_with_comments[node].first` for every node, from one Comment::Associator
/// walk over the file (helpers::rspec::first_comment walks it per query).
pub struct FirstComments(std::collections::HashMap<(usize, usize), Option<usize>>);

impl FirstComments {
    pub fn new(src: &crate::source::Source, program: &Node) -> Self {
        use helpers::comment_association::{Associator, skipped_directives};
        let mut a = Associator::new(src, skipped_directives(src));
        ruby_prism::Visit::visit(&mut a, program);
        let mut map = std::collections::HashMap::new();
        // Associator#comments_of takes the first node with the span.
        for n in &a.nodes {
            map.entry((n.0, n.1)).or_insert_with(|| n.2.first().map(|&c| src.comments[c].start));
        }
        FirstComments(map)
    }

    /// The start of the first comment associated with the node spanning `start..end`.
    pub fn first(&self, start: usize, end: usize) -> Option<usize> {
        self.0.get(&(start, end)).copied().flatten()
    }
}

/// CommentsHelp#source_range_with_comment: from the newline before the line of the node's first
/// associated comment (when above the node), else before the node's line, to the end of its last
/// line.
pub fn source_range_with_comment(src: &crate::source::Source, comments: &FirstComments, node: &Node) -> (usize, usize) {
    let (s, e) = helpers::node_types::range(node);
    let first = comments.first(s, e).filter(|&c| src.line_of(c) < src.line_of(s));
    let begin = src.line_start(src.line_of(first.unwrap_or(s))).saturating_sub(1);
    (begin, helpers::rspec::line_range(src, src.line_of(e)).1)
}

/// The parser `block` (BlockNode without numbered or `it` parameters, or a lambda literal) at
/// `ancestors[i]`: its full range (the owning call's for a BlockNode) and the owner's method name.
pub fn parser_block_at(ancestors: &[Node], i: usize) -> Option<((usize, usize), String)> {
    let n = &ancestors[i];
    if n.as_lambda_node().is_some() {
        return Some((helpers::node_types::range(n), "lambda".into()));
    }
    if !n.as_block_node().is_some_and(|b| helpers::node_types::plain_block_params(b.parameters())) {
        return None;
    }
    let owner = ancestors.get(i.checked_sub(1)?)?;
    Some((helpers::node_types::range(owner), owner.as_call_node().map(|c| method_name(&c).to_string()).unwrap_or_default()))
}

/// The parser parent of a node whose ancestors are `ancestors`, when that parent is a `block`
/// (the node is the block body's only statement): the block's range.
pub fn parent_block(ancestors: &[Node]) -> Option<(usize, usize)> {
    let mut i = ancestors.len().checked_sub(1)?;
    if ancestors[i].as_statements_node().is_some_and(|s| s.body().len() == 1) {
        i = i.checked_sub(1)?;
    }
    parser_block_at(ancestors, i).map(|(r, _)| r)
}

/// `node = node.parent if field_definition_with_body?(node.parent)`: the field's own block, or the
/// `field` block whose body is this field alone. Returns the field node's range and name.
pub fn field_node(cx: &Cx, call: &CallNode, name: String) -> ((usize, usize), String) {
    let t = cx.src.target_ruby;
    if call.block().and_then(|b| b.as_block_node()).is_some_and(|b| helpers::node_types::plain_block_params(b.parameters())) {
        return (helpers::node_types::range(&call.as_node()), name);
    }
    let anc = cx.ancestors;
    let mut i = anc.len();
    if i > 0 && anc[i - 1].as_statements_node().is_some_and(|s| s.body().len() == 1) {
        i -= 1;
    }
    if i >= 2
        && let Some(b) = anc[i - 1].as_block_node()
        && helpers::node_types::plain_block_params(b.parameters())
        && let Some(owner) = anc[i - 2].as_call_node()
        && let Some(owner_name) = field_name(&owner, t)
    {
        return (helpers::node_types::range(&anc[i - 2]), owner_name);
    }
    (send_range(call), name)
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_and_snake_case() {
        assert_eq!(underscore_parts("a_b"), 2);
        assert_eq!(underscore_parts("ab_"), 1);
        assert_eq!(underscore_parts("_ab"), 2);
        assert_eq!(underscore_parts("a__b"), 3);
        assert_eq!(underscore_parts(""), 0);
        assert!(is_snake_case("first_name?"));
        assert!(!is_snake_case("firstName"));
        assert!(is_snake_case("Foo\nbar"));
    }
}
