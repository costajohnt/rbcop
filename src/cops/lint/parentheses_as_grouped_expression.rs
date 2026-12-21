use crate::prelude::*;

pub const NAME: &str = "Lint/ParenthesesAsGroupedExpression";
pub static COP: ParenthesesAsGroupedExpression = ParenthesesAsGroupedExpression;
pub struct ParenthesesAsGroupedExpression;

/// invalid_bare_argument? on a parenthesized first argument: not a single expression, else unwrap
/// single-expression parens, then `a, b = c` / `a = b, c`, `and`/`or`, `x rescue y`, `x in y`,
/// `not x`, or a modifier `if`/`unless`/`while`/`until`.
fn invalid_bare_argument(src: &crate::source::Source, paren: &ruby_prism::ParenthesesNode) -> bool {
    let mut node = match paren.body() {
        None => return true,
        Some(b) => match b.as_statements_node() {
            Some(s) if s.body().len() == 1 => s.body().iter().next().unwrap(),
            Some(_) => return true,
            None => b,
        },
    };
    // not_a_single_expression?: a `;` beside the expression.
    let (outer, inner) = (paren.location(), node.location());
    let semicolon = |t: &crate::source::Token| {
        t.kind == crate::token_kind::PM_TOKEN_SEMICOLON
            && !(inner.start_offset() <= t.start && t.end <= inner.end_offset())
            && (outer.start_offset()..outer.end_offset()).contains(&t.start)
    };
    if text(&outer).contains(';') && src.tokens().iter().any(semicolon) {
        return true;
    }
    while let Some(p) = node.as_parentheses_node() {
        node = match p.body() {
            None => return false,
            Some(b) => match b.as_statements_node() {
                Some(s) if s.body().len() == 1 => s.body().iter().next().unwrap(),
                Some(_) => return false,
                None => b,
            },
        };
    }
    multiple_values_assignment(&node) || keyword_operator_or_modifier(&node) || command_call_operand(&node)
}

/// multiple_values_assignment?: `a, b = c`, or an assignment of an array without brackets.
fn multiple_values_assignment(node: &Node) -> bool {
    if node.as_multi_write_node().is_some() {
        return true;
    }
    let bare = |v: &Node| v.as_array_node().is_some_and(|a| a.opening_loc().is_none());
    match node.as_call_node() {
        Some(c) => setter_name(method_name(&c)) && send_args(&c).last().is_some_and(bare),
        None => assignment_parts(node).is_some_and(|(_, value)| bare(&value)),
    }
}

/// `assignment_method?`
fn setter_name(name: &str) -> bool {
    name.ends_with('=') && !matches!(name, "==" | "===" | "!=" | "<=" | ">=")
}

/// keyword_operator? || modifier_expression?
fn keyword_operator_or_modifier(node: &Node) -> bool {
    if let Some(a) = node.as_and_node() {
        return a.operator_loc().as_slice() == b"and";
    }
    if let Some(o) = node.as_or_node() {
        return o.operator_loc().as_slice() == b"or";
    }
    if node.as_rescue_modifier_node().is_some() || node.as_match_predicate_node().is_some() {
        return true;
    }
    if let Some(c) = node.as_call_node() {
        return !is_csend(&c) && method_name(&c) == "!" && c.message_loc().is_some_and(|m| m.as_slice() == b"not");
    }
    if let Some(i) = node.as_if_node() {
        return i.if_keyword_loc().is_some_and(|k| k.as_slice() == b"if") && i.end_keyword_loc().is_none();
    }
    if let Some(u) = node.as_unless_node() {
        return u.end_keyword_loc().is_none();
    }
    if let Some(w) = node.as_while_node() {
        return w.end_keyword_loc().is_none() && !w.is_begin_modifier();
    }
    if let Some(u) = node.as_until_node() {
        return u.end_keyword_loc().is_none() && !u.is_begin_modifier();
    }
    false
}

/// command_call_operand?: an assignment (or setter/index assignment) whose value, or a `!` whose
/// operand, is a command call (possibly through more of them).
fn command_call_operand(node: &Node) -> bool {
    if let Some((_, value)) = assignment_parts(node) {
        return command_call_value(&value);
    }
    let Some(call) = node.as_call_node() else { return command_call_with_do_block(node) };
    let name = method_name(&call);
    // call_type? && assignment_method?: `children.last` is the last argument.
    if call.block().is_none_or(|b| b.as_block_node().is_none()) && setter_name(name) {
        return send_args(&call).last().is_some_and(command_call_value);
    }
    // send_type? && prefix_bang?
    if !is_csend(&call) && name == "!" && call.message_loc().is_some_and(|m| m.as_slice() == b"!") {
        return call.receiver().is_some_and(|r| command_call_value(&r));
    }
    command_call_with_do_block(node)
}

/// command_call_with_do_block?: the base of the receiver chain is a command call with a `do` block.
fn command_call_with_do_block(node: &Node) -> bool {
    let block = match node.as_call_node() {
        Some(call) => match call.block().and_then(|b| b.as_block_node()) {
            Some(b) => Some(b),
            None => return call.receiver().is_some_and(|r| command_call_with_do_block(&r)),
        },
        None => node.as_super_node().and_then(|s| s.block()).and_then(|b| b.as_block_node()),
    };
    block.is_some_and(|b| b.closing_loc().as_slice() == b"end") && command_call(node)
}

fn command_call_value(node: &Node) -> bool {
    command_call(node) || command_call_operand(node)
}

/// command_call?: a send/csend, `super` or `yield` (a block's send node for a block) with arguments
/// and without parentheses, not an operator method.
fn command_call(node: &Node) -> bool {
    if let Some(call) = node.as_call_node() {
        return !send_args(&call).is_empty()
            && call.closing_loc().is_none_or(|c| c.as_slice() != b")")
            && !helpers::node_types::is_operator_method(method_name(&call));
    }
    if let Some(sup) = node.as_super_node() {
        let block_pass = sup.block().is_some_and(|b| b.as_block_argument_node().is_some());
        return (sup.arguments().is_some() || block_pass) && sup.rparen_loc().is_none();
    }
    if let Some(y) = node.as_yield_node() {
        return y.arguments().is_some() && y.rparen_loc().is_none();
    }
    false
}

impl Cop for ParenthesesAsGroupedExpression {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let call = node.as_call_node().unwrap();
        let args = send_args(&call);
        // Only a `(...)` first argument both is a `parenthesized_call?` and starts with `(`
        // without making `chained_calls?` true.
        let [arg] = args.as_slice() else { return };
        let Some(paren) = arg.as_parentheses_node() else { return };
        if helpers::node_types::is_operator_method(method_name(&call))
            || call.equal_loc().is_some()
            || call.opening_loc().is_some()
            || invalid_bare_argument(cx.src, &paren)
        {
            return;
        }
        let Some(sel) = call.message_loc() else { return };
        let arg_start = arg.location().start_offset();
        if arg_start <= sel.end_offset() {
            return;
        }
        let sel_end = sel.end_offset();
        let msg = format!("`{}` interpreted as grouped expression.", node_text(arg));
        cx.add_fix(sel_end, arg_start, msg, |c| c.remove(sel_end, arg_start));
    }
}
