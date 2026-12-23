use crate::prelude::*;
use ruby_prism::{BlockParametersNode, Location};
use std::cell::Cell;

pub const NAME: &str = "Style/Lambda";
pub static COP: Lambda = Lambda;
pub struct Lambda;

fn span(l: &Location) -> (usize, usize) {
    (l.start_offset(), l.end_offset())
}

/// Parser `args` children as source: regular arguments, then `; shadow` ones. With
/// `parenthesize_defaults` (LambdaLiteralToMethodCorrector#argument_source, 1.92), a default value
/// that is an operator expression is parenthesized, since `|x = a || b|` would not parse.
fn lambda_arg_string(bp: &BlockParametersNode, parenthesize_defaults: bool) -> String {
    let mut regular: Vec<String> = Vec::new();
    if let Some(p) = bp.parameters() {
        regular = parameter_nodes(&p).iter().map(|a| argument_source(a, parenthesize_defaults)).collect();
    }
    let shadow: Vec<&str> = bp.locals().iter().map(|l| node_text(&l)).collect();
    let mut s = regular.join(", ");
    if !shadow.is_empty() {
        s.push_str(&format!("; {}", shadow.join(", ")));
    }
    s
}

fn argument_source(arg: &Node, parenthesize_defaults: bool) -> String {
    let value = match (arg.as_optional_parameter_node(), arg.as_optional_keyword_parameter_node()) {
        (Some(o), _) => o.value(),
        (_, Some(k)) => k.value(),
        _ => return node_text(arg).to_string(),
    };
    if !parenthesize_defaults || !operator_expression(&value) {
        return node_text(arg).to_string();
    }
    let start = arg.location().start_offset();
    let name = &arg.location().as_slice()[..value.location().start_offset() - start];
    format!("{}({})", String::from_utf8_lossy(name), node_text(&value))
}

/// `operator_expression?`: a range, `if`, `and`/`or`, or an operator method call other than `[]`.
fn operator_expression(node: &Node) -> bool {
    if matches!(
        node,
        Node::RangeNode { .. } | Node::IfNode { .. } | Node::UnlessNode { .. } | Node::AndNode { .. } | Node::OrNode { .. }
    ) {
        return true;
    }
    let Some(c) = node.as_call_node().filter(|c| c.block().is_none_or(|b| b.as_block_node().is_none())) else {
        return false;
    };
    let name = method_name(&c);
    name != "[]" && helpers::node_types::is_operator_method(name)
}

/// `rescue_or_ensure_clause?` on a lambda body: an implicit begin with `rescue` (not a modifier)
/// or `ensure`.
fn rescue_or_ensure_clause(body: Option<Node>) -> bool {
    body.and_then(|b| b.as_begin_node())
        .is_some_and(|b| b.begin_keyword_loc().is_none() && (b.rescue_clause().is_some() || b.ensure_clause().is_some()))
}

/// Parser `args` is empty (no parameters and no shadow args).
fn args_empty(bp: &BlockParametersNode) -> bool {
    bp.parameters().is_none_or(|p| parameter_nodes(&p).is_empty()) && bp.locals().iter().next().is_none()
}

impl Cop for Lambda {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE, kind::LAMBDA_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let style = cx.cfg.str("EnforcedStyle").unwrap_or("line_count_dependent");
        let src = cx.src;
        if let Some(call) = node.as_call_node() {
            // `lambda { }`: the send source must be exactly `lambda`
            let Some(block) = call.block().and_then(|b| b.as_block_node()) else { return };
            if method_name(&call) != "lambda" {
                return;
            }
            let (s, e) = send_range(&call);
            if &src.text[s..e] != "lambda" {
                return;
            }
            let multiline = src.line_of(block.opening_loc().start_offset()) != src.line_of(block.closing_loc().start_offset());
            let offending = match style {
                "literal" => true,
                "line_count_dependent" => !multiline,
                _ => false,
            };
            if !offending {
                return;
            }
            let msg = format!("Use the `-> {{ ... }}` lambda literal syntax for {} lambdas.", modifier(style, multiline));
            // autocorrect_method_to_literal
            let params = block.parameters().and_then(|p| p.as_block_parameters_node());
            let args = params.as_ref().filter(|bp| !args_empty(bp)).map(|bp| {
                let closing = bp.closing_loc().map_or(bp.location().end_offset(), |c| c.end_offset());
                let mut arg_str = lambda_arg_string(bp, false);
                // 1.92: follow Layout/SpaceInsideParens and Layout/SpaceInLambdaLiteral.
                if helpers::alignment::enabled_cop_str(cx, "Layout/SpaceInsideParens", "EnforcedStyle")
                    .is_some_and(|s| s == "space" || s == "compact")
                {
                    arg_str = format!(" {arg_str} ");
                }
                arg_str = format!("({arg_str})");
                if helpers::alignment::enabled_cop_str(cx, "Layout/SpaceInLambdaLiteral", "EnforcedStyle").as_deref()
                    == Some("require_space")
                {
                    arg_str = format!(" {arg_str}");
                }
                (arg_str, block.opening_loc().end_offset(), closing)
            });
            let args_range = params.as_ref().filter(|bp| !args_empty(bp)).map(|bp| span(&bp.location()));
            report(cx, (s, e), msg, args_range, |c| {
                c.replace(s, e, "->");
                if let Some((arg_str, rs, re)) = &args {
                    c.insert_after(s, e, arg_str);
                    c.remove(*rs, *re);
                }
            });
            return;
        }
        let l = node.as_lambda_node().unwrap();
        let (open, close) = (span(&l.opening_loc()), span(&l.closing_loc()));
        let multiline = src.line_of(open.0) != src.line_of(close.0);
        let offending = match style {
            "lambda" => true,
            "line_count_dependent" => multiline,
            _ => false,
        };
        if !offending {
            return;
        }
        // uncorrectable_lambda_literal? (1.92): no offense in a pattern, nor for a do-end body with
        // rescue/ensure that would need `{ }` delimiters.
        if helpers::pattern_matching_help::in_pattern(cx.ancestors, span(&node.location())) {
            return;
        }
        let braces = l.opening_loc().as_slice() == b"{";
        let unparenthesized_arg = arg_to_unparenthesized_call(node, cx.ancestors);
        if rescue_or_ensure_clause(l.body()) && !braces && unparenthesized_arg {
            return;
        }
        let msg = format!("Use the `lambda` method for {} lambdas.", modifier(style, multiline));
        let sel = span(&l.operator_loc());
        let params = l.parameters();
        // parser block (not numblock/itblock) and its `args` node
        let bp = params.as_ref().and_then(|p| p.as_block_parameters_node());
        let block_type = params.is_none() || bp.is_some();
        let empty = bp.as_ref().is_none_or(args_empty);
        let args_loc = bp.as_ref().map(|b| span(&b.location()));
        let args_open = bp.as_ref().and_then(|b| b.opening_loc()).map(|o| o.start_offset());
        let args_close = bp.as_ref().and_then(|b| b.closing_loc()).map(|o| o.end_offset());
        let parenthesized = bp.as_ref().and_then(|b| b.opening_loc()).is_some_and(|o| o.as_slice() == b"(");
        let arg_str = bp.as_ref().map(|b| lambda_arg_string(b, true)).unwrap_or_default();
        let bytes = src.text.as_bytes();
        let separating_space = bytes.get(open.0 + 2).is_some_and(|&c| helpers::parser_tokens::is_ruby_space(c));
        report(cx, sel, msg, args_loc.filter(|_| !empty), |c| {
            // remove_unparenthesized_whitespace
            if let (false, false, Some((as_, ae))) = (empty, parenthesized, args_loc) {
                c.remove_preceding(as_, ae, as_ - sel.1);
                // 1.92: the whitespace before the body collapses to one space.
                if open.0 > ae + 1 {
                    c.replace(ae, open.0, " ");
                }
            }
            if block_type {
                let needs_space = (Some(open.0) == args_close && Some(sel.1) == args_open) || open.0 == sel.1;
                if needs_space {
                    c.insert_before(open.0, open.1, " ");
                }
                if let Some((as_, ae)) = args_loc {
                    c.remove(as_, ae);
                }
            }
            c.replace(sel.0, sel.1, "lambda");
            if !braces && unparenthesized_arg {
                if !separating_space {
                    c.insert_after(open.0, open.1, " ");
                }
                c.replace(open.0, open.1, "{");
                c.replace(close.0, close.1, "}");
            }
            if !empty {
                c.insert_after(open.0, open.1, &format!(" |{arg_str}|"));
            }
        });
    }
}

/// Adds the offense; the correction is skipped inside the arguments of a lambda corrected before,
/// whose own arguments (`args`) are then ignored.
fn report(cx: &mut Cx, at: (usize, usize), msg: String, args: Option<(usize, usize)>, fix: impl FnOnce(&mut Corrector)) {
    let ignored = cx.state::<Vec<(usize, usize)>>().iter().any(|&(s, e)| s <= at.0 && at.1 <= e);
    let ran = Cell::new(false);
    let fix = |c: &mut Corrector| {
        if !ignored {
            fix(c);
            ran.set(true);
        }
    };
    cx.add_fix_then(at.0, at.1, msg, fix, |cx| {
        if ran.get() {
            cx.state::<Vec<(usize, usize)>>().extend(args);
        }
    });
}

fn modifier(style: &str, multiline: bool) -> &'static str {
    match (style, multiline) {
        ("line_count_dependent", true) => "multiline",
        ("line_count_dependent", false) => "single line",
        _ => "all",
    }
}

/// LambdaLiteralToMethodCorrector#arg_to_unparenthesized_call?: an argument (possibly a hash
/// pair value) of a `send` without parentheses.
fn arg_to_unparenthesized_call(node: &Node, ancestors: &[Node]) -> bool {
    let mut i = ancestors.len();
    let mut current = (node.location().start_offset(), node.location().end_offset());
    let next = |i: &mut usize| -> Option<usize> {
        while *i > 0 {
            *i -= 1;
            let k = kind::of(&ancestors[*i]);
            let single_stmt = k == kind::STATEMENTS_NODE && frame(&ancestors[*i]) == Frame::Transparent;
            if k != kind::ARGUMENTS_NODE && !single_stmt {
                return Some(*i);
            }
            if single_stmt {
                // a lone statement under parens/program etc. is that parent's child directly
                continue;
            }
        }
        None
    };
    let Some(mut p) = next(&mut i) else { return false };
    if kind::of(&ancestors[p]) == kind::ASSOC_NODE {
        let Some(h) = next(&mut i) else { return false };
        current = (ancestors[h].location().start_offset(), ancestors[h].location().end_offset());
        let Some(pp) = next(&mut i) else { return false };
        p = pp;
    }
    let Some(call) = ancestors[p].as_call_node() else { return false };
    if is_csend(&call) || call.opening_loc().is_some_and(|o| o.as_slice() == b"(") {
        return false;
    }
    // sibling_index > 1: not the receiver
    !call.receiver().is_some_and(|r| (r.location().start_offset(), r.location().end_offset()) == current)
}
