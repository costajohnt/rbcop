use crate::helpers::endless_method_body_help::{Place, command_call, place};
use crate::helpers::node_types::{is_assignment, range};
use crate::helpers::parser_parent::{is_operator_keyword, is_ternary, parser_parent, parser_parent_index};
use crate::helpers::range_help::{Side, Surrounding, range_with_surrounding_space};
use crate::helpers::ruby_string::lstrip;
use crate::helpers::whole_lines::range_by_whole_lines;
use crate::prelude::*;
use crate::source::Source;
use ruby_prism::BeginNode;

pub const NAME: &str = "Style/RedundantBegin";
pub static COP: RedundantBegin = RedundantBegin;
pub struct RedundantBegin;

const MSG: &str = "Redundant `begin` block detected.";

enum Op {
    Replace(usize, usize, String),
    Remove(usize, usize),
    InsertBefore(usize, usize, String),
    InsertAfter(usize, usize, String),
}

/// A kwbegin seen in pre-order: its range and, when not `allowable_kwbegin?`, its offense (without
/// edits when `end_cannot_join_statement_line?`, which reports nothing).
struct Kwbegin {
    start: usize,
    end: usize,
    offense: Option<(usize, usize, Option<Vec<Op>>)>,
}

#[derive(Default)]
struct State(Vec<Kwbegin>);

impl Cop for RedundantBegin {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[
            kind::DEF_NODE,
            kind::IF_NODE,
            kind::UNLESS_NODE,
            kind::CASE_NODE,
            kind::CASE_MATCH_NODE,
            kind::WHILE_NODE,
            kind::UNTIL_NODE,
            kind::BLOCK_NODE,
            kind::BEGIN_NODE,
        ]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        match kind::of(node) {
            kind::DEF_NODE => {
                let def = node.as_def_node().unwrap();
                if def.equal_loc().is_some() {
                    return;
                }
                if let Some(b) = kwbegin_body(def.body()) {
                    register_simple(cx, &b);
                }
            }
            kind::IF_NODE | kind::UNLESS_NODE => {
                if is_pattern_guard(node, cx.ancestors) {
                    return;
                }
                let ternary = is_ternary(node);
                for branch in if_branches(node) {
                    inspect_branch(cx, branch, ternary);
                }
            }
            kind::CASE_NODE => {
                let n = node.as_case_node().unwrap();
                for w in n.conditions().iter() {
                    inspect_branch(cx, w.as_when_node().and_then(|w| w.statements()).map(|s| s.as_node()), false);
                }
                inspect_branch(cx, n.else_clause().and_then(|e| e.statements()).map(|s| s.as_node()), false);
            }
            kind::CASE_MATCH_NODE => {
                let n = node.as_case_match_node().unwrap();
                for w in n.conditions().iter() {
                    inspect_branch(cx, w.as_in_node().and_then(|w| w.statements()).map(|s| s.as_node()), false);
                }
                inspect_branch(cx, n.else_clause().and_then(|e| e.statements()).map(|s| s.as_node()), false);
            }
            kind::WHILE_NODE | kind::UNTIL_NODE => {
                let (closing, post, body) = match node.as_while_node() {
                    Some(w) => (w.end_keyword_loc(), w.is_begin_modifier(), w.statements()),
                    None => {
                        let u = node.as_until_node().unwrap();
                        (u.end_keyword_loc(), u.is_begin_modifier(), u.statements())
                    }
                };
                if closing.is_none() || post {
                    return;
                }
                inspect_branch(cx, body.map(|s| s.as_node()), false);
            }
            kind::BLOCK_NODE => {
                let b = node.as_block_node().unwrap();
                if cx.config.target_ruby < 2.5 || b.opening_loc().as_slice() == b"{" {
                    return;
                }
                if let Some(k) = kwbegin_body(b.body()) {
                    register_simple(cx, &k);
                }
            }
            _ => {
                let Some(b) = node.as_begin_node().filter(|b| b.begin_keyword_loc().is_some()) else { return };
                let parent = parser_parent(cx.ancestors);
                let loc = node.location();
                let offense = (!allowable(cx, &b, parent)).then(|| {
                    let kw = b.begin_keyword_loc().unwrap();
                    (kw.start_offset(), kw.end_offset(), plan(cx.src, &b, cx.ancestors))
                });
                cx.state::<State>().0.push(Kwbegin { start: loc.start_offset(), end: loc.end_offset(), offense });
            }
        }
    }

    fn on_file(&self, cx: &mut Cx) {
        // on_kwbegin: register the last offensive kwbegin (pre-order) in each kwbegin's subtree.
        let Some(state) = cx.state.take() else { return };
        let Ok(state) = state.downcast::<State>() else { return };
        let all = &state.0;
        let src = cx.src;
        for k in all {
            let last = all.iter().filter(|o| o.offense.is_some() && k.start <= o.start && o.end <= k.end).max_by_key(|o| o.start);
            if let Some((s, e, Some(ops))) = last.and_then(|o| o.offense.as_ref()) {
                // on_kwbegin is a callback per kwbegin: a clobbering correction ends only this one.
                crate::runner::own_callback(NAME, src, Some(k.start), || cx.add_fix(*s, *e, MSG, |c| apply(c, ops)));
            }
        }
    }
}

fn apply(c: &mut Corrector, ops: &[Op]) {
    for op in ops {
        match op {
            Op::Replace(s, e, t) => c.replace(*s, *e, t),
            Op::Remove(s, e) => c.remove(*s, *e),
            Op::InsertBefore(s, e, t) => c.insert_before(*s, *e, t),
            Op::InsertAfter(s, e, t) => c.insert_after(*s, *e, t),
        }
    }
}

/// A body that is a single kwbegin (`kwbegin_type?`).
fn kwbegin_body(body: Option<Node<'_>>) -> Option<BeginNode<'_>> {
    let stmts: Vec<_> = body?.as_statements_node()?.body().iter().collect();
    match stmts.as_slice() {
        [only] => only.as_begin_node().filter(|b| b.begin_keyword_loc().is_some()),
        _ => None,
    }
}

/// inspect_branches: a kwbegin branch without rescue/ensure. `ternary`: the branches are a
/// ternary's.
fn inspect_branch(cx: &mut Cx, branch: Option<Node>, ternary: bool) {
    let Some(b) = kwbegin_body(branch) else { return };
    // A lonely `else` (accepted up to Ruby 2.5) keeps the begin, like rescue/ensure.
    if !contain_rescue_or_ensure(&b)
        && b.else_clause().is_none()
        && !(ternary && ternary_operand_requiring_begin(&b, children(&b).len()))
    {
        register_simple(cx, &b);
    }
}

/// `ternary_operand_requiring_begin?` once the parent is known to be a ternary: `n` is the
/// kwbegin's parser child count.
fn ternary_operand_requiring_begin(b: &BeginNode, n: usize) -> bool {
    n != 1 || children(b).first().is_some_and(low_precedence_statement)
}

/// register_offense where the parent is a def/block/loop/branching node: remove `begin` and `end`.
fn register_simple(cx: &mut Cx, b: &BeginNode) {
    let kw = b.begin_keyword_loc().unwrap();
    let Some(end) = End::of(cx.src, b, None) else { return };
    let removed = end.removed();
    cx.add_fix(kw.start_offset(), kw.end_offset(), MSG, |c| {
        c.remove(kw.start_offset(), kw.end_offset());
        c.remove(removed.0, removed.1);
    });
}

/// rubocop-ast IfNode#branches, as Prism statement holders.
fn if_branches<'pr>(node: &Node<'pr>) -> Vec<Option<Node<'pr>>> {
    if let Some(u) = node.as_unless_node() {
        if u.end_keyword_loc().is_none() {
            return vec![];
        }
        let mut out = vec![u.statements().map(|s| s.as_node())];
        if let Some(e) = u.else_clause() {
            out.push(e.statements().map(|s| s.as_node()));
        }
        return out;
    }
    let n = node.as_if_node().unwrap();
    let ternary = n.if_keyword_loc().is_none();
    if !ternary && n.if_keyword_loc().is_some_and(|k| k.as_slice() == b"if") && n.end_keyword_loc().is_none() {
        return vec![];
    }
    let mut out = vec![n.statements().map(|s| s.as_node())];
    match n.subsequent() {
        Some(s) if ternary => out.push(s.as_else_node().unwrap().statements().map(|s| s.as_node())),
        Some(s) if s.as_if_node().is_some() => out.extend(if_branches(&s)),
        Some(s) => out.push(s.as_else_node().unwrap().statements().map(|s| s.as_node())),
        None => {}
    }
    out
}

fn children<'pr>(b: &BeginNode<'pr>) -> Vec<Node<'pr>> {
    b.statements().map(|s| s.body().iter().collect()).unwrap_or_default()
}

/// `contain_rescue_or_ensure?`: also a first statement `x rescue y`, a parser `rescue` node as well.
fn contain_rescue_or_ensure(b: &BeginNode) -> bool {
    b.rescue_clause().is_some()
        || b.ensure_clause().is_some()
        || children(b).first().is_some_and(|s| s.as_rescue_modifier_node().is_some())
}

/// allowable_kwbegin?
fn allowable(cx: &Cx, b: &BeginNode, parent: Option<&Node>) -> bool {
    let mut n = children(b).len();
    if contain_rescue_or_ensure(b) {
        return true;
    }
    if let Some(e) = b.else_clause() {
        // Below 2.6 the parser gem reads a lonely `else` body as more kwbegin statements.
        if cx.config.target_ruby >= 2.6 {
            return true;
        }
        n += e.statements().map_or(0, |s| s.body().len());
    }
    if n == 0 || (parent.is_some() && n >= 2) {
        return true;
    }
    let Some(p) = parent else { return false };
    (is_assignment(p) && (n != 1 || too_long_when_joined(cx, b) || multiline_memoization(cx, b, p)))
        || p.as_while_node().is_some_and(|w| w.is_begin_modifier())
        || p.as_until_node().is_some_and(|w| w.is_begin_modifier())
        || p.as_call_node().is_some_and(|c| !is_csend(&c))
        || is_operator_keyword(p)
        || (is_ternary(p) && ternary_operand_requiring_begin(b, n))
}

/// `multiline_memoization?`: Style/MultilineMemoization would put the `begin` back.
fn multiline_memoization(cx: &Cx, b: &BeginNode, parent: &Node) -> bool {
    is_or_asgn(parent)
        && helpers::alignment::cop_enabled(cx, "Style/MultilineMemoization")
        && children(b).first().is_some_and(|s| {
            let (start, end) = range(s);
            cx.src.line_of(start) != cx.src.line_of(end) && low_precedence_statement(s)
        })
}

/// `or_asgn_type?`
fn is_or_asgn(node: &Node) -> bool {
    is_assignment(node) && assignment_parts(node).is_some_and(|(op, _)| op.as_slice() == b"||=")
}

/// `parentheses_required?(statement, parent)` where the parser parent (an assignment, `return`,
/// `next`, `break` or a default value) is `ancestors[parent]`.
fn parentheses_required(statement: &Node, ancestors: &[Node], parent: usize) -> bool {
    if low_precedence_statement(statement) {
        return true;
    }
    if statement.as_return_node().is_some() || !command_call(statement) {
        return false;
    }
    if !is_assignment(&ancestors[parent]) {
        return is_default_value(&ancestors[parent]);
    }
    let mut top = parent;
    while let Some(i) = parser_parent_index(ancestors, top).filter(|&i| is_assignment(&ancestors[i])) {
        top = i;
    }
    // statement_position?
    place(&ancestors[..top]) == Place::Operand
}

/// `optarg` / `kwoptarg`
fn is_default_value(node: &Node) -> bool {
    matches!(kind::of(node), kind::OPTIONAL_PARAMETER_NODE | kind::OPTIONAL_KEYWORD_PARAMETER_NODE)
}

/// The last parser child's end, or the `begin` keyword's (`statement_end_pos`).
fn statement_end(src: &Source, b: &BeginNode) -> usize {
    let end = |s: Option<ruby_prism::StatementsNode>, keyword: ruby_prism::Location| {
        s.map_or(keyword.end_offset(), |s| s.location().end_offset())
    };
    if let Some(e) = b.ensure_clause() {
        return end(e.statements(), e.ensure_keyword_loc());
    }
    if let Some(e) = b.else_clause() {
        return end(e.statements(), e.else_keyword_loc());
    }
    if let Some(last) = std::iter::successors(b.rescue_clause(), |r| r.subsequent()).last() {
        return helpers::resbody::range(src, &last).1;
    }
    end(b.statements(), b.begin_keyword_loc().unwrap())
}

/// How the `end` of a kwbegin goes.
struct End {
    keyword: (usize, usize),
    /// The start of `range_with_end_line_break`.
    line_break: usize,
    /// The line break before `end` directly follows the last statement.
    joins: bool,
    /// `code_after_end_on_its_own_line?`
    code_after: bool,
}

impl End {
    /// None when `end_cannot_join_statement_line?`. `condition` is the modifier `if` after the `end`.
    fn of(src: &Source, b: &BeginNode, condition: Option<(usize, usize)>) -> Option<Self> {
        let end = b.end_keyword_loc()?;
        let keyword = (end.start_offset(), end.end_offset());
        let left = Surrounding { side: Side::Left, ..Default::default() };
        let line_break = range_with_surrounding_space(src.text, keyword.0, keyword.1, left).0;
        let rest = rest_of_line(src, condition.map_or(keyword.1, |c| c.1));
        let code_after = src.begins_its_line(keyword.0) && !rest.is_empty() && !rest.starts_with('#');
        let joins = line_break == statement_end(src, b);
        (!code_after || joins).then_some(End { keyword, line_break, joins, code_after })
    }

    /// `correct_end` without a modifier `if`.
    fn removed(&self) -> (usize, usize) {
        (if self.code_after { self.line_break } else { self.keyword.0 }, self.keyword.1)
    }

    /// `modifier_form_closing_removal_range` for the condition ending at `condition_end`.
    fn removed_with_condition(&self, src: &Source, condition_end: usize) -> (usize, usize) {
        if self.joins {
            (self.line_break, condition_end)
        } else if rest_of_line(src, condition_end).is_empty() {
            range_by_whole_lines(src.text, self.keyword.0, condition_end, true)
        } else {
            // Only a comment can follow here, and it stays on its own line.
            let right = Surrounding { side: Side::Right, newlines: false, ..Default::default() };
            range_with_surrounding_space(src.text, self.keyword.0, condition_end, right)
        }
    }
}

fn rest_of_line<'a>(src: &Source<'a>, end: usize) -> &'a str {
    lstrip(src.text[end..].split('\n').next().unwrap_or(""))
}

/// The corrector block of register_offense for the kwbegin whose Prism ancestors are `ancestors`;
/// None when it reports no offense.
fn plan(src: &Source, b: &BeginNode, ancestors: &[Node]) -> Option<Vec<Op>> {
    let parent_index = parser_parent_index(ancestors, ancestors.len());
    let parent = parent_index.map(|i| &ancestors[i]);
    let kw = b.begin_keyword_loc().unwrap();
    let (ks, ke) = (kw.start_offset(), kw.end_offset());
    let first = children(b).into_iter().next();
    let mut ops = Vec::new();
    match (parent, &first) {
        (Some(p), Some(first))
            if is_assignment(p)
                || is_default_value(p)
                || matches!(kind::of(p), kind::RETURN_NODE | kind::NEXT_NODE | kind::BREAK_NODE) =>
        {
            let mut source = node_text(first).to_string();
            if parentheses_required(first, ancestors, parent_index.unwrap()) {
                source = format!("({source})");
            }
            let (fs, fe) = (first.location().start_offset(), first.location().end_offset());
            ops.push(Op::Replace(ks, ke, source));
            ops.push(Op::Remove(ke, fe));
            let comments = &src.text[ke..fs];
            if !comments.chars().all(|c| c.is_whitespace() || c == '\0') {
                let loc = p.location();
                ops.push(Op::InsertBefore(loc.start_offset(), loc.end_offset(), comments.to_string()));
            }
        }
        _ => {
            let endless = parent.and_then(|p| p.as_def_node()).is_some_and(|d| d.equal_loc().is_some());
            let (s, e) = if endless { range_with_surrounding_space(src.text, ks, ke, Surrounding::default()) } else { (ks, ke) };
            ops.push(Op::Remove(s, e));
        }
    }
    let loc = b.as_node().location();
    let multiline = src.line_of(loc.start_offset()) != src.line_of(loc.end_offset());
    // use_modifier_form_after_multiline_begin_block?: not when the kwbegin is the condition.
    let is_condition = parent.is_some_and(|p| {
        let pred = p.as_if_node().map(|i| i.predicate()).or_else(|| p.as_unless_node().map(|u| u.predicate()));
        pred.is_some_and(|c| c.location().start_offset() == loc.start_offset())
    });
    let condition = parent.and_then(modifier_if).filter(|_| multiline && !is_condition);
    let end = End::of(src, b, condition)?;
    let (s, e) = match (condition, &first) {
        (Some((cs, ce)), Some(first)) => {
            let (fs, fe) = range(first);
            ops.push(Op::InsertAfter(fs, fe, format!(" {}", &src.text[cs..ce])));
            end.removed_with_condition(src, ce)
        }
        _ => end.removed(),
    };
    ops.push(Op::Remove(s, e));
    Some(ops)
}

/// `low_precedence_statement?`: a modifier conditional or loop, `not x`, or `and`/`or`.
fn low_precedence_statement(node: &Node) -> bool {
    if node.as_if_node().is_some() || node.as_unless_node().is_some() {
        return modifier_if(node).is_some();
    }
    if let Some(w) = node.as_while_node() {
        return w.end_keyword_loc().is_none() && !w.is_begin_modifier();
    }
    if let Some(u) = node.as_until_node() {
        return u.end_keyword_loc().is_none() && !u.is_begin_modifier();
    }
    if let Some(c) = node.as_call_node() {
        return !is_csend(&c) && method_name(&c) == "!" && c.message_loc().is_some_and(|m| m.as_slice() == b"not");
    }
    is_operator_keyword(node) && !helpers::parser_parent::is_logical_operator(node)
}

/// `too_long_when_joined?`: the single statement would not fit on the `begin` line.
fn too_long_when_joined(cx: &Cx, b: &BeginNode) -> bool {
    let Some(statement) = children(b).into_iter().next() else { return false };
    if !helpers::alignment::cop_enabled(cx, "Layout/LineLength") {
        return false;
    }
    let Some(max) = cx.config.for_cop("Layout/LineLength").num("Max").map(crate::config::value::Num::f64) else {
        return false;
    };
    // rubocop-ast `single_line?`: a block statement compares its brace lines, so a multi-line
    // chain ending in a one-line `{ }` block counts with its whole (multi-line) source length.
    // ponytail: lambda and super blocks use their first/last lines; port them if a corpus hits one.
    if !helpers::rspec::single_line(cx.src, &statement) {
        return false;
    }
    let (s, e) = (statement.location().start_offset(), statement.location().end_offset());
    let mut length = cx.src.char_len(&cx.src.text[s..e]);
    if low_precedence_statement(&statement) {
        // parentheses_width
        length += if helpers::statement_modifier::space_inside_parens(cx) { 4 } else { 2 };
    }
    (cx.src.column(b.as_node().location().start_offset()) + length) as f64 > max
}

/// A modifier if/unless: the range from its keyword to the end of its condition.
fn modifier_if(node: &Node) -> Option<(usize, usize)> {
    if let Some(n) = node.as_if_node() {
        let kw = n.if_keyword_loc().filter(|k| k.as_slice() == b"if" && n.end_keyword_loc().is_none())?;
        return Some((kw.start_offset(), n.predicate().location().end_offset()));
    }
    let n = node.as_unless_node().filter(|u| u.end_keyword_loc().is_none())?;
    Some((n.unless_keyword_loc().start_offset(), n.predicate().location().end_offset()))
}
