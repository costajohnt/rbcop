use crate::prelude::*;
use ruby_prism::{CallNode, Visit};

pub const NAME: &str = "RSpec/InstanceVariable";
pub static COP: InstanceVariable = InstanceVariable;
pub struct InstanceVariable;

/// example_context?: `(any_block (send nil? {#Examples.all #Hooks.all #Helpers.all #Subjects.all} ...) ...)`
fn example_context(l: &helpers::rspec::Language, call: &CallNode) -> bool {
    let n = method_name(call);
    call.receiver().is_none() && (l.example(n) || l.hook(n) || l.helper(n) || l.subject(n))
}

/// example_group_block?: `(any_block (send #rspec? {#SharedGroups.all #ExampleGroups.all #Includes.all} ...) ...)`
fn example_group_block(l: &helpers::rspec::Language, call: &CallNode) -> bool {
    let n = method_name(call);
    helpers::rspec::rspec_recv(call) && (l.shared_group(n) || l.example_group(n) || l.include(n))
}

/// class_scope?: `(any_block {(send (const nil? {:Class :Module}) :new ...)
/// (send _ {:class_eval :module_eval} ...)} ...)`, a block whose body runs on a class or module.
fn class_scope(call: &CallNode) -> bool {
    if is_csend(call) {
        return false;
    }
    match method_name(call) {
        "class_eval" | "module_eval" => true,
        "new" => call
            .receiver()
            .and_then(|r| r.as_constant_read_node())
            .is_some_and(|c| matches!(c.name().as_slice(), b"Class" | b"Module")),
        _ => false,
    }
}

/// The `def`s whose parent is the block of `call` (its lone statement, or one of its statements
/// or of the parentheses that are its lone statement: `enclosing_block(def_node.parent)`).
fn block_defs(call: &CallNode, out: &mut Vec<usize>) {
    let Some(stmts) = helpers::rspec::block_of(call).and_then(|b| b.body()).and_then(|b| b.as_statements_node()) else {
        return;
    };
    let stmts: Vec<Node> = stmts.body().iter().collect();
    let inner = match &stmts[..] {
        [one] => one.as_parentheses_node().and_then(|p| p.body()).and_then(|b| b.as_statements_node()),
        _ => None,
    };
    let inner: Vec<Node> = inner.map(|s| s.body().iter().collect()).unwrap_or_default();
    for d in stmts.iter().chain(&inner).filter_map(|n| n.as_def_node()) {
        if d.receiver().is_none() {
            out.push(d.location().start_offset());
        }
    }
}

impl Cop for InstanceVariable {
    fn kinds(&self) -> &'static [usize] {
        &[kind::PROGRAM_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let l = helpers::rspec::lang(cx);
        let assignment_only = cx.cfg.bool("AssignmentOnly") == Some(true);
        helpers::rspec::each_top_level_group(&l, node, |_, group, _| {
            struct V<'a> {
                l: &'a helpers::rspec::Language,
                /// in_example_scope?: the nearest `def` or deciding block says the code runs on
                /// the example
                in_scope: bool,
                /// starts of the methods defined directly in an example group
                group_defs: Vec<usize>,
                reads: Vec<((usize, usize), Vec<u8>)>,
                assigned: Vec<Vec<u8>>,
            }
            impl<'pr> Visit<'pr> for V<'_> {
                fn visit_call_node(&mut self, n: &CallNode<'pr>) {
                    let before = self.in_scope;
                    if helpers::rspec::block_of(n).is_some() {
                        if example_context(self.l, n) {
                            self.in_scope = true;
                        } else if class_scope(n) {
                            self.in_scope = false;
                        }
                        if example_group_block(self.l, n) {
                            block_defs(n, &mut self.group_defs);
                        }
                    }
                    ruby_prism::visit_call_node(self, n);
                    self.in_scope = before;
                }
                fn visit_def_node(&mut self, n: &ruby_prism::DefNode<'pr>) {
                    let before = self.in_scope;
                    // a `defs` never runs on the example; a `def` does when an example group holds it
                    self.in_scope = n.receiver().is_none() && self.group_defs.contains(&n.location().start_offset());
                    ruby_prism::visit_def_node(self, n);
                    self.in_scope = before;
                }
                fn visit_instance_variable_read_node(&mut self, n: &ruby_prism::InstanceVariableReadNode<'pr>) {
                    if self.in_scope {
                        self.reads.push((helpers::rspec::node_range(&n.as_node()), n.name().as_slice().to_vec()));
                    }
                }
                fn visit_instance_variable_write_node(&mut self, n: &ruby_prism::InstanceVariableWriteNode<'pr>) {
                    self.assigned.push(n.name().as_slice().to_vec());
                    ruby_prism::visit_instance_variable_write_node(self, n);
                }
                fn visit_instance_variable_operator_write_node(&mut self, n: &ruby_prism::InstanceVariableOperatorWriteNode<'pr>) {
                    self.assigned.push(n.name().as_slice().to_vec());
                    ruby_prism::visit_instance_variable_operator_write_node(self, n);
                }
                fn visit_instance_variable_or_write_node(&mut self, n: &ruby_prism::InstanceVariableOrWriteNode<'pr>) {
                    self.assigned.push(n.name().as_slice().to_vec());
                    ruby_prism::visit_instance_variable_or_write_node(self, n);
                }
                fn visit_instance_variable_and_write_node(&mut self, n: &ruby_prism::InstanceVariableAndWriteNode<'pr>) {
                    self.assigned.push(n.name().as_slice().to_vec());
                    ruby_prism::visit_instance_variable_and_write_node(self, n);
                }
                fn visit_instance_variable_target_node(&mut self, n: &ruby_prism::InstanceVariableTargetNode<'pr>) {
                    self.assigned.push(n.name().as_slice().to_vec());
                }
            }
            let mut v = V { l: &l, in_scope: false, group_defs: Vec::new(), reads: Vec::new(), assigned: Vec::new() };
            v.visit(group);
            let (reads, assigned) = (v.reads, v.assigned);
            for ((s, e), name) in reads {
                if assignment_only && !assigned.contains(&name) {
                    continue;
                }
                cx.add(
                    s,
                    e,
                    "Avoid instance variables - use let, a method call, or a local variable (if possible).",
                );
            }
        });
    }
}
