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
/// `Object.instance_methods` as loaded with RuboCop and the plugin (the same list on Ruby 3.3 and
/// 4.0, compare helpers::nil_methods).
const CONFLICT_FIELD_NAMES: &[&str] = &[
    "context", "object", "raw_value", "class", "module", "def", "undef", "begin", "rescue", "ensure", "end", "if",
    "unless", "then", "elsif", "else", "case", "when", "while", "until", "for", "break", "next", "redo", "retry", "in",
    "do", "return", "yield", "super", "self", "nil", "true", "false", "and", "or", "not", "alias", "defined?", "BEGIN",
    "END", "__LINE__", "__FILE__", "!", "!=", "!~", "<=>", "==", "===", "__id__", "__send__", "clone",
    "define_singleton_method", "display", "dup", "enum_for", "eql?", "equal?", "extend", "freeze", "frozen?", "hash",
    "inspect", "instance_eval", "instance_exec", "instance_of?", "instance_variable_defined?",
    "instance_variable_get", "instance_variable_set", "instance_variables", "is_a?", "itself", "kind_of?", "method",
    "methods", "nil?", "object_id", "private_methods", "protected_methods", "public_method", "public_methods",
    "public_send", "remove_instance_variable", "respond_to?", "send", "singleton_class", "singleton_method",
    "singleton_methods", "tap", "to_enum", "to_json", "to_s", "to_yaml", "yield_self",
];

/// `CONFLICT_FIELD_NAMES.include?(name)`
pub fn is_conflict_field_name(name: &str) -> bool {
    CONFLICT_FIELD_NAMES.contains(&name)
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
