use crate::helpers::discourse as d;
use crate::helpers::rspec::{Language, rspec_recv};
use crate::helpers::thread_safety::{Anc, parser_ancestors};
use crate::prelude::*;
use ruby_prism::CallNode;

pub const NAME: &str = "Discourse/NoIterationOverRSpecDefinitions";
pub static COP: NoIterationOverRSpecDefinitions = NoIterationOverRSpecDefinitions;
pub struct NoIterationOverRSpecDefinitions;

const ITERATION_METHODS: &[&str] = &[
    "combination", "permutation", "product", "repeated_combination", "repeated_permutation", "step", "with_index",
    "with_object",
];

/// `(send #rspec? {#ExampleGroups.all #Examples.all} ...)`
fn is_definition(l: &Language, call: &CallNode) -> bool {
    rspec_recv(call) && (l.example_group(method_name(call)) || l.example(method_name(call)))
}

/// runtime_scope?: `(any_block (send #rspec? {#Examples.all #Hooks.all #Helpers.all #Subjects.all} ...) ...)`
fn is_runtime_scope(l: &Language, call: &CallNode) -> bool {
    let n = method_name(call);
    rspec_recv(call) && (l.example(n) || l.hook(n) || l.helper(n) || l.subject(n))
}

/// iteration? of a block on `method`.
fn is_iteration(method: &str) -> bool {
    is_enumerator_method(method)
        || helpers::node_types::ENUMERABLE_METHODS.contains(&method)
        || ITERATION_METHODS.contains(&method)
}

impl Cop for NoIterationOverRSpecDefinitions {
    fn kinds(&self) -> &'static [usize] {
        &[kind::PROGRAM_NODE, kind::CALL_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let Some(call) = node.as_call_node() else { return d::on_new_investigation(cx) };
        if call.receiver().is_some_and(|r| !helpers::rspec::is_explicit_rspec(&r)) {
            return;
        }
        let l = d::language(cx);
        if !is_definition(&l, &call) {
            return;
        }
        // The definition's own block is skipped by both walks, so they start outside it.
        let ancestors = parser_ancestors(cx.ancestors);
        if ancestors.iter().filter_map(|a| a.block_call()).any(|c| is_runtime_scope(&l, &c)) {
            return;
        }
        for a in &ancestors {
            let iterates = match a {
                Anc::Node(Node::DefNode { .. } | Node::ClassNode { .. } | Node::ModuleNode { .. }) => return,
                Anc::Node(n) => matches!(n, Node::WhileNode { .. } | Node::UntilNode { .. } | Node::ForNode { .. }),
                Anc::Block { .. } => match a.block_call() {
                    Some(c) if is_definition(&l, &c) => return,
                    Some(c) => is_iteration(method_name(&c)),
                    // `super do` and `-> {}`
                    None => false,
                },
            };
            if iterates {
                let Some(selector) = call.message_loc() else { return };
                let msg = "Do not generate RSpec examples or groups with iterators.";
                return cx.add(selector.start_offset(), selector.end_offset(), msg);
            }
        }
    }
}
