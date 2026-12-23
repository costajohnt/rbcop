use crate::helpers::endless_method_body_help::{Place, place};
use crate::helpers::parser_parent::{is_ternary, is_top_const, parser_parent};
use crate::helpers::node_types::range;
use crate::helpers::parser_tokens::is_ruby_space;
use crate::helpers::range_help::{Side, Surrounding, range_with_surrounding_space};
use crate::helpers::ruby_string::strip;
use crate::helpers::whole_lines::range_by_whole_lines;
use crate::prelude::*;
use crate::cops::style_struct_inheritance::DefinesConstants;
use ruby_prism::Visit;

pub const NAME: &str = "Style/DataInheritance";
pub static COP: DataInheritance = DataInheritance;
pub struct DataInheritance;

impl Cop for DataInheritance {
    fn correctable(&self) -> bool {
        true
    }
    fn ruby_range(&self) -> (f64, f64) {
        (3.2, f64::MAX)
    }
    fn kinds(&self) -> &'static [usize] {
        &[kind::CLASS_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let class = node.as_class_node().unwrap();
        let (Some(parent), Some(op)) = (class.superclass(), class.inheritance_operator_loc()) else { return };
        let Some(call) = parent.as_call_node() else { return };
        // {(send (const {nil? cbase} :Data) :define ...) (block (send ...) ...)}
        let block = call.block().filter(|b| b.as_block_node().is_some());
        if is_csend(&call)
            || method_name(&call) != "define"
            || !call.receiver().is_some_and(|r| is_top_const(&r, "Data"))
            || block.as_ref().is_some_and(|b| {
                b.as_block_node().unwrap().parameters().is_some_and(|p| p.as_block_parameters_node().is_none())
            })
        {
            return;
        }
        if let Some(body) = class.body() {
            let mut v = DefinesConstants::default();
            v.visit(&body);
            if v.0 {
                return;
            }
        }
        let src = cx.src.text;
        let kw = class.class_keyword_loc();
        let right = Surrounding { side: Side::Right, newlines: false, ..Default::default() };
        let kw_range = range_with_surrounding_space(src, kw.start_offset(), kw.end_offset(), right);
        let pl = parent.location();
        let (ps, pe) = (pl.start_offset(), pl.end_offset());
        let loc = node.location();
        let class_end = class.end_keyword_loc();
        let class_last = class_end.end_offset();
        let left_operand = left_operand(cx.ancestors, loc.start_offset());
        enum Parent {
            Block(Option<(usize, usize)>, (usize, usize)),
            /// The empty body's `end`, and whether the arguments get parentheses.
            Remove((usize, usize), bool),
            InsertAfter,
        }
        let fix = if let Some(b) = &block {
            let b = b.as_block_node().unwrap();
            let (open, close) = (b.opening_loc(), b.closing_loc());
            let braces = text(&open) == "{";
            let o = Surrounding { newlines: false, ..Default::default() };
            let end = range_with_surrounding_space(src, close.start_offset(), close.end_offset(), o);
            Parent::Block(braces.then(|| (open.start_offset(), open.end_offset())), end)
        } else {
            // range_for_empty_class_body
            let whole = range_by_whole_lines(src, class_end.start_offset(), class_last, true);
            let bare_end = src[pe..class_end.start_offset()].bytes().all(|c| c == b';' || is_ruby_space(c));
            let range = if class.body().is_some() {
                None
            } else if bare_end {
                Some((pe, class_last))
            } else {
                // end_line_kept?
                (!left_operand && strip(&src[whole.0..whole.1]) == "end").then_some(whole)
            };
            let statement = !matches!(place(cx.ancestors), Place::Operand | Place::DefBody { endless: true });
            range.map_or(Parent::InsertAfter, |r| Parent::Remove(r, !statement))
        };
        // parenthesize_arguments: from the selector to the first argument, and the last one.
        let args = send_args(&call);
        let parens = match (call.opening_loc(), call.message_loc(), args.first(), args.last()) {
            (None, Some(sel), Some(first), Some(last)) => Some(((sel.end_offset(), range(first).0), range(last))),
            _ => None,
        };
        let msg = "Don't extend an instance initialized by `Data.define`. Use a block to customize the class.";
        cx.add_fix(ps, pe, msg, |c| {
            c.remove(kw_range.0, kw_range.1);
            c.replace(op.start_offset(), op.end_offset(), "=");
            let parenthesize = |c: &mut Corrector| {
                if let Some((open, last)) = parens {
                    c.replace(open.0, open.1, "(");
                    c.insert_after(last.0, last.1, ")");
                }
            };
            match &fix {
                Parent::Block(open, (s, e)) => {
                    if let Some((os, oe)) = open {
                        c.replace(*os, *oe, "do");
                    }
                    c.remove(*s, *e);
                }
                Parent::Remove((s, e), args) => {
                    c.remove(*s, *e);
                    if *args {
                        parenthesize(c);
                    }
                }
                Parent::InsertAfter => {
                    parenthesize(c);
                    c.insert_after(ps, pe, " do");
                }
            }
            if left_operand {
                c.insert_before(kw_range.0, kw_range.1, "(");
                c.insert_after(class_last, class_last, ")");
            }
        });
    }
}

/// `left_operand?` for the class starting at `start`: what follows it would become part of the
/// assigned value.
fn left_operand(ancestors: &[Node], start: usize) -> bool {
    let Some(p) = parser_parent(ancestors) else { return false };
    let first = match p {
        Node::CallNode { .. } => p.as_call_node().unwrap().receiver(),
        Node::IfNode { .. } if is_ternary(p) => Some(p.as_if_node().unwrap().predicate()),
        Node::AndNode { .. } => Some(p.as_and_node().unwrap().left()),
        Node::OrNode { .. } => Some(p.as_or_node().unwrap().left()),
        Node::RangeNode { .. } => p.as_range_node().unwrap().left(),
        Node::MatchRequiredNode { .. } => Some(p.as_match_required_node().unwrap().value()),
        Node::MatchPredicateNode { .. } => Some(p.as_match_predicate_node().unwrap().value()),
        _ => None,
    };
    first.is_some_and(|n| n.as_class_node().is_some() && n.location().start_offset() == start)
}
