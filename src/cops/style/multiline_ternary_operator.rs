use crate::helpers::heredoc::{Span, body_range, parts};
use crate::helpers::parser_parent::{is_ternary, parser_parent};
use crate::prelude::*;
use std::cell::Cell;

pub const NAME: &str = "Style/MultilineTernaryOperator";
pub static COP: MultilineTernaryOperator = MultilineTernaryOperator;
pub struct MultilineTernaryOperator;

const MSG_IF: &str = "Avoid multi-line ternary operators, use `if` or `unless` instead.";
const MSG_SINGLE_LINE: &str = "Avoid multi-line ternary operators, use single-line instead.";

/// The single statement of a ternary branch.
fn first_statement<'pr>(stmts: Option<ruby_prism::StatementsNode<'pr>>) -> Option<Node<'pr>> {
    stmts.and_then(|s| s.body().iter().next())
}

/// `node.each_node(:any_str).select(&:heredoc?)`: opening range, body range, terminator end.
fn heredocs(node: &Node) -> Vec<(Span, Span, usize)> {
    #[derive(Default)]
    struct V(Vec<(Span, Span, usize)>);
    impl V {
        fn check(&mut self, node: &Node) {
            if let (Some((opening, end, _)), Some(body)) = (parts(node), body_range(node)) {
                self.0.push((opening, body, end.1));
            }
        }
    }
    impl<'pr> ruby_prism::Visit<'pr> for V {
        fn visit_branch_node_enter(&mut self, node: Node<'pr>) {
            self.check(&node);
        }
        fn visit_leaf_node_enter(&mut self, node: Node<'pr>) {
            self.check(&node);
        }
    }
    let mut v = V::default();
    ruby_prism::Visit::visit(&mut v, node);
    v.0
}

impl Cop for MultilineTernaryOperator {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::IF_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        if !is_ternary(node) {
            return;
        }
        let n = node.as_if_node().unwrap();
        let loc = node.location();
        let (start, end) = (loc.start_offset(), loc.end_offset());
        let src = cx.src;
        if src.line_of(start) == src.line_of(end) {
            return;
        }
        let parent = parser_parent(cx.ancestors);
        // SINGLE_LINE_TYPES = return break next send csend super yield, minus setter sends;
        // `defined?` without parentheses (1.92).
        let single_line = parent.is_some_and(|p| match kind::of(p) {
            kind::RETURN_NODE | kind::BREAK_NODE | kind::NEXT_NODE | kind::SUPER_NODE | kind::YIELD_NODE => true,
            kind::DEFINED_NODE => p.as_defined_node().unwrap().lparen_loc().is_none(),
            kind::CALL_NODE => !is_assignment_method(p),
            _ => false,
        });
        let else_stmts = n.subsequent().and_then(|e| e.as_else_node()).and_then(|e| e.statements());
        // heredoc_body_outside_branch? (a branch is not its heredocs' bodies)
        let branches = [Some(n.predicate()), first_statement(n.statements()), first_statement(else_stmts)];
        let outside_branch = |b: &Node| {
            let branch_end = b.location().end_offset();
            heredocs(b).iter().any(|&(_, _, he)| he > branch_end && !(single_line && he > end))
        };
        if branches.iter().flatten().any(outside_branch) {
            return;
        }
        // outer_heredoc_body_inside?
        if heredocs(&cx.ancestors[0]).iter().any(|&((os, oe), (bs, be), _)| {
            !(start <= os && oe <= end) && start < be && bs < end
        }) {
            return;
        }
        // CommentsHelp#comments_in_range: up to the line the else branch starts on.
        let else_line = src.line_of(branches[2].as_ref().map_or(end, |b| b.location().start_offset()));
        let [cond, if_src, else_src] = branches.map(|b| b.map_or("", |n| node_text(&n)));
        let replacement = if single_line {
            format!("{cond} ? {if_src} : {else_src}")
        } else {
            format!("if {cond}\n  {if_src}\nelse\n  {else_src}\nend")
        };
        if src.text[start..end] == replacement {
            return;
        }
        let msg = if single_line { MSG_SINGLE_LINE } else { MSG_IF };
        let comments: String = src
            .comments_in_lines(src.line_of(start), else_line)
            .iter()
            .map(|c| format!("{}\n", &src.text[c.start..c.end]))
            .collect();
        let parent_range = parent.map(|_| {
            let r = parser_ancestor_ranges(cx.ancestors)[0];
            (r.1, r.2)
        });
        let ignored = cx.state::<Vec<(usize, usize)>>().iter().any(|&(a, b)| a <= start && end <= b);
        let ran = Cell::new(false);
        let fix = |c: &mut Corrector| {
            if ignored {
                return;
            }
            c.replace(start, end, &replacement);
            if let Some((ps, pe)) = parent_range
                && !comments.is_empty()
            {
                c.insert_before(ps, pe, &comments);
            }
            ran.set(true);
        };
        cx.add_fix_then(start, end, msg, fix, |cx| {
            if ran.get() {
                cx.state::<Vec<(usize, usize)>>().push((start, end));
            }
        });
    }
}

/// `send_type? && assignment_method?` on a call whose name ends in `=` but is not a comparison.
fn is_assignment_method(node: &Node) -> bool {
    let call = node.as_call_node().unwrap();
    let name = method_name(&call);
    name.ends_with('=') && !matches!(name, "==" | "===" | "!=" | "<=" | ">=") && !is_csend(&call)
}
