use crate::prelude::*;
use helpers::select_by::plain_send;
use helpers::node_types::{is_operator_method, range};

pub const NAME: &str = "Style/RedundantInterpolation";
pub static COP: RedundantInterpolation = RedundantInterpolation;
pub struct RedundantInterpolation;

/// `variable? || reference?`
fn is_variable(node: &Node) -> bool {
    matches!(
        kind::of(node),
        kind::LOCAL_VARIABLE_READ_NODE
            | kind::IT_LOCAL_VARIABLE_READ_NODE
            | kind::INSTANCE_VARIABLE_READ_NODE
            | kind::CLASS_VARIABLE_READ_NODE
            | kind::GLOBAL_VARIABLE_READ_NODE
            | kind::NUMBERED_REFERENCE_READ_NODE
            | kind::BACK_REFERENCE_READ_NODE
    )
}

/// `void_value?`: `(return).to_s` is a syntax error, unlike `"#{return}"`.
fn void_value(node: &Node, target_ruby: f64) -> bool {
    let last = |s: Option<ruby_prism::StatementsNode>| {
        s.and_then(|s| s.body().iter().last()).is_some_and(|n| void_value(&n, target_ruby))
    };
    let else_void = |e: Option<ruby_prism::ElseNode>| e.is_some_and(|e| last(e.statements()));
    match node {
        Node::ReturnNode { .. }
        | Node::BreakNode { .. }
        | Node::NextNode { .. }
        | Node::RedoNode { .. }
        | Node::RetryNode { .. } => true,
        Node::MatchRequiredNode { .. } => target_ruby >= 3.0,
        Node::ParenthesesNode { .. } => {
            last(node.as_parentheses_node().unwrap().body().and_then(|b| b.as_statements_node()))
        }
        Node::IfNode { .. } => {
            let n = node.as_if_node().unwrap();
            last(n.statements())
                && n.subsequent().is_some_and(|s| match s.as_else_node() {
                    Some(e) => last(e.statements()),
                    None => void_value(&s, target_ruby),
                })
        }
        Node::UnlessNode { .. } => {
            let n = node.as_unless_node().unwrap();
            last(n.statements()) && else_void(n.else_clause())
        }
        Node::RescueModifierNode { .. } => {
            let n = node.as_rescue_modifier_node().unwrap();
            void_value(&n.expression(), target_ruby) && void_value(&n.rescue_expression(), target_ruby)
        }
        Node::BeginNode { .. } => {
            let n = node.as_begin_node().unwrap();
            let body = last(n.statements());
            let protected = match n.rescue_clause() {
                None => body,
                Some(_) if n.else_clause().is_some() => body && else_void(n.else_clause()),
                Some(first) => {
                    let mut clauses = std::iter::successors(Some(first), |r| r.subsequent());
                    body && clauses.all(|r| last(r.statements()))
                }
            };
            protected || n.ensure_clause().is_some_and(|e| last(e.statements()))
        }
        _ => false,
    }
}

impl Cop for RedundantInterpolation {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::INTERPOLATED_STRING_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let s = node.as_interpolated_string_node().unwrap();
        let parts: Vec<_> = s.parts().iter().collect();
        let [part] = parts.as_slice() else { return };
        // `implicit_concatenation?` / `embedded_in_percent_array?`
        if let Some(p) = cx.ancestors.last() {
            if p.as_interpolated_string_node().is_some() {
                return;
            }
            if p.as_array_node().is_some_and(|a| helpers::percent_literal::percent_type(&a).is_some()) {
                return;
            }
        }
        let (Some(open), Some(close)) = (s.opening_loc(), s.closing_loc()) else { return };
        let loc = node.location();
        let (ns, ne) = (loc.start_offset(), loc.end_offset());
        let msg = "Prefer `to_s` over string interpolation.";

        if let Some(v) = part.as_embedded_variable_node() {
            let replacement = format!("{}.to_s", node_text(&v.variable()));
            cx.add_fix(ns, ne, msg, |c| c.replace(ns, ne, &replacement));
            return;
        }
        let Some(e) = part.as_embedded_statements_node() else { return };
        let children: Vec<Node> = e.statements().map(|s| s.body().iter().collect()).unwrap_or_default();
        if children.last().is_some_and(|c| void_value(c, cx.config.target_ruby)) {
            return;
        }
        // single_variable_interpolation?: the variable or call, and the range between the selector
        // and the first argument of a call that needs parentheses.
        let last_line = |n: usize| cx.src.line_of(n);
        let single = match children.as_slice() {
            [child] if last_line(range(child).1) != last_line(e.location().end_offset()) => None,
            [child] if is_variable(child) => Some((range(child), None)),
            [child] => plain_send(child).filter(|c| !is_operator_method(method_name(c))).map(|call| {
                let parenthesized = call.closing_loc().is_some_and(|l| l.as_slice() == b")");
                let first = send_args(&call).first().filter(|_| !parenthesized).map(|a| range(a).0);
                (range(child), call.message_loc().map(|sel| sel.end_offset()).zip(first))
            }),
            _ => None,
        };
        if let Some(((s, e), args_begin)) = single {
            cx.add_fix(ns, ne, msg, |c| {
                if let Some((sel_end, first)) = args_begin {
                    c.replace(sel_end, first, "(");
                }
                c.remove(ns, s);
                c.replace(e, ne, if args_begin.is_some() { ").to_s" } else { ".to_s" });
            });
            return;
        }
        let (o, cl) = ((open.start_offset(), open.end_offset()), (close.start_offset(), close.end_offset()));
        let (eo, ec) = (e.opening_loc(), e.closing_loc());
        let (eo, ec) = ((eo.start_offset(), eo.end_offset()), (ec.start_offset(), ec.end_offset()));
        cx.add_fix(ns, ne, msg, |c| {
            c.replace(o.0, o.1, "");
            c.replace(cl.0, cl.1, "");
            c.replace(eo.0, eo.1, "(");
            c.replace(ec.0, ec.1, ").to_s");
        });
    }
}
