use crate::helpers::node_types::range;
use crate::helpers::parser_parent::parser_parent;
use crate::helpers::range_help::{Side, Surrounding, range_with_surrounding_space};
use crate::helpers::ruby_string::{rstrip, strip};
use crate::helpers::whole_lines::range_by_whole_lines;
use crate::prelude::*;
use crate::source::Source;
use ruby_prism::Visit;

pub const NAME: &str = "Style/RedundantInitialize";
pub static COP: RedundantInitialize = RedundantInitialize;
pub struct RedundantInitialize;

impl Cop for RedundantInitialize {
    fn correctable(&self) -> bool {
        true
    }
    fn kinds(&self) -> &'static [usize] {
        &[kind::DEF_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let def = node.as_def_node().unwrap();
        if def.receiver().is_some() || def.name().as_slice() != b"initialize" {
            return;
        }
        let params = def.parameters();
        // `forwards?`: restarg, kwrestarg, forward_args / forward_arg.
        if params.as_ref().is_some_and(|p| {
            parser_rest(p.rest()).is_some_and(|r| r.as_rest_parameter_node().is_some())
                || p.keyword_rest().is_some_and(|k| {
                    k.as_keyword_rest_parameter_node().is_some() || k.as_forwarding_parameter_node().is_some()
                })
        }) {
            return;
        }
        let loc = node.location();
        let (start, end) = (loc.start_offset(), loc.end_offset());
        let end_line = helpers::comments_help::find_end_line(cx, node);
        if helpers::comments_help::allow_comments(cx, cx.src.line_of(start), end_line) {
            return;
        }
        // removal_range; None is `!removable?`.
        let Some((rs, re)) = removal_range(cx, (start, end)) else { return };
        let args = params.as_ref().map(parameter_nodes).unwrap_or_default();
        let msg = match def.body() {
            None if args.is_empty() => "Remove unnecessary empty `initialize` method.",
            None => return,
            Some(body) => {
                let Some(stmts) = body.as_statements_node() else { return };
                let mut it = stmts.body().iter();
                let (Some(stmt), None) = (it.next(), it.next()) else { return };
                // `(def _ (args $arg*) $({super zsuper} ...))`
                let names = args
                    .iter()
                    .map(|a| a.as_required_parameter_node().map(|r| r.name().as_slice()))
                    .collect::<Option<Vec<_>>>();
                let Some(names) = names else { return };
                if let Some(sup) = stmt.as_super_node() {
                    if sup.block().is_some_and(|b| b.as_block_node().is_some()) {
                        return;
                    }
                    // `args.map(&:name) == super_node.arguments.map { |a| a.children[0] }`
                    let mut sargs: Vec<Node> = sup.arguments().map(|a| a.arguments().iter().collect()).unwrap_or_default();
                    sargs.extend(sup.block());
                    let first_child = |a: &Node| -> Option<Vec<u8>> {
                        if let Some(l) = a.as_local_variable_read_node() {
                            return Some(l.name().as_slice().to_vec());
                        }
                        if let Some(l) = a.as_local_variable_write_node() {
                            return Some(l.name().as_slice().to_vec());
                        }
                        a.as_symbol_node().filter(|s| s.value_loc().is_some()).map(|s| s.unescaped().to_vec())
                    };
                    if sargs.len() != names.len()
                        || !sargs.iter().zip(&names).all(|(a, n)| first_child(a).is_some_and(|c| c == *n))
                    {
                        return;
                    }
                } else if let Some(z) = stmt.as_forwarding_super_node() {
                    if z.block().is_some() {
                        return;
                    }
                } else {
                    return;
                }
                "Remove unnecessary `initialize` method."
            }
        };
        cx.add_fix(start, end, msg, |c| c.remove(rs, re));
    }
}

/// `removal_range` for the `initialize` at `def`, or None when removing it would change other code
/// (`!removable?`).
fn removal_range(cx: &Cx, def: (usize, usize)) -> Option<(usize, usize)> {
    // statement_of: `private def initialize` goes as a whole.
    let private = parser_parent(cx.ancestors).and_then(|p| p.as_call_node()).filter(|c| {
        c.receiver().is_none()
            && method_name(c) == "private"
            && c.block().is_none()
            && matches!(call_args(c).as_slice(), [only] if range(only) == def)
    });
    let (statement, ancestors) = match private {
        Some(c) => (range(&c.as_node()), &cx.ancestors[..cx.ancestors.len() - 2]),
        None => (def, cx.ancestors),
    };
    if !discarded(statement, ancestors) {
        return None;
    }
    let src = cx.src;
    let comment = src.comment_on_line(src.line_of(statement.1));
    if !own_lines(src, statement, comment) {
        return shared_line_range(src, statement, ancestors);
    }
    Some(match comment {
        Some(_) => {
            let right = Surrounding { side: Side::Right, ..Default::default() };
            range_with_surrounding_space(src.text, statement.0, statement.1, right)
        }
        None => range_by_whole_lines(src.text, statement.0, statement.1, true),
    })
}

/// `own_lines?`: nothing but a `;` or a comment shares the lines of the statement.
fn own_lines(src: &Source, (start, end): (usize, usize), comment: Option<&Comment>) -> bool {
    let (ls, le) = range_by_whole_lines(src.text, start, end, false);
    let code = match comment {
        Some(c) => strip(src.slice(ls, c.start.max(ls))),
        None => {
            let lines = strip(src.slice(ls, le));
            rstrip(lines.strip_suffix(';').unwrap_or(lines))
        }
    };
    code == src.slice(start, end)
}

/// `shared_line_range`: the statement and what separates it from a sibling on the same line, unless
/// a heredoc body is in the way.
fn shared_line_range(src: &Source, (start, end): (usize, usize), ancestors: &[Node]) -> Option<(usize, usize)> {
    let siblings: Vec<_> = ancestors.last()?.as_statements_node()?.body().iter().map(|n| range(&n)).collect();
    let i = siblings.iter().position(|s| s.0 == start)?;
    let following = siblings.get(i + 1).filter(|f| src.line_of(f.0) == src.line_of(end));
    let preceding = i.checked_sub(1).map(|i| siblings[i]).filter(|p| src.line_of(p.1) == src.line_of(start));
    let removed = match (following, preceding) {
        (Some(f), _) => (start, f.0),
        (None, Some(p)) => (p.1, end),
        _ => return None,
    };
    let mut heredocs = Heredocs(Vec::new());
    heredocs.visit(src.root.as_ref()?);
    let blocked = heredocs.0.iter().any(|&(opening, (body, body_end), heredoc_end)| {
        if start <= opening && opening < end {
            // heredoc_body_after?
            heredoc_end > end
        } else {
            // foreign_heredoc_body_in?
            removed.0 < body_end && body < removed.1
        }
    });
    (!blocked).then_some(removed)
}

/// Heredocs as `(opening start, body range, heredoc_end end)`.
struct Heredocs(Vec<(usize, (usize, usize), usize)>);

impl<'pr> Visit<'pr> for Heredocs {
    fn visit_branch_node_enter(&mut self, node: Node<'pr>) {
        use helpers::heredoc::{body_range, parts};
        if let (Some((opening, end, _)), Some(body)) = (parts(&node), body_range(&node)) {
            self.0.push((opening.0, body, end.1));
        }
    }
    fn visit_leaf_node_enter(&mut self, node: Node<'pr>) {
        self.visit_branch_node_enter(node);
    }
}

/// `statement?`: the value of the node at `node`, whose Prism ancestors are `ancestors`, is dropped,
/// here or by the node it is the value of.
fn discarded(node: (usize, usize), ancestors: &[Node]) -> bool {
    let Some((parent, above)) = ancestors.split_last() else { return true };
    if let Some(statements) = parent.as_statements_node() {
        if statements.body().iter().last().is_some_and(|l| range(&l) != node) {
            return true;
        }
        let Some((owner, above)) = above.split_last() else { return true };
        return match owner {
            Node::ProgramNode { .. }
            | Node::EnsureNode { .. }
            | Node::ForNode { .. }
            | Node::BlockNode { .. }
            | Node::LambdaNode { .. }
            | Node::DefNode { .. }
            | Node::ClassNode { .. }
            | Node::ModuleNode { .. }
            | Node::SingletonClassNode { .. } => true,
            // `begin ... end while x` is a `while_post`, whose body is not looked at.
            Node::WhileNode { .. } => !owner.as_while_node().unwrap().is_begin_modifier(),
            Node::UntilNode { .. } => !owner.as_until_node().unwrap().is_begin_modifier(),
            Node::ParenthesesNode { .. } | Node::BeginNode { .. } | Node::IfNode { .. } | Node::UnlessNode { .. } => {
                discarded(range(owner), above)
            }
            // The value of the enclosing `if`, `case` or `begin`.
            Node::ElseNode { .. } | Node::WhenNode { .. } | Node::InNode { .. } | Node::RescueNode { .. } => {
                let clauses = above.iter().rev().take_while(|a| a.as_rescue_node().is_some()).count();
                let above = &above[..above.len() - clauses];
                above.split_last().is_none_or(|(n, above)| discarded(range(n), above))
            }
            _ => false,
        };
    }
    match parent {
        // A body with `rescue` or `ensure`.
        Node::DefNode { .. }
        | Node::ClassNode { .. }
        | Node::ModuleNode { .. }
        | Node::SingletonClassNode { .. }
        | Node::BlockNode { .. }
        | Node::LambdaNode { .. } => {
            body_of(parent).is_some_and(|b| b.as_begin_node().is_some() && range(&b) == node)
        }
        // `elsif`
        Node::IfNode { .. } => {
            parent.as_if_node().unwrap().subsequent().is_some_and(|s| range(&s) == node)
                && discarded(range(parent), above)
        }
        Node::RescueModifierNode { .. } => discarded(range(parent), above),
        _ => false,
    }
}

fn body_of<'pr>(node: &Node<'pr>) -> Option<Node<'pr>> {
    match node {
        Node::DefNode { .. } => node.as_def_node().unwrap().body(),
        Node::ClassNode { .. } => node.as_class_node().unwrap().body(),
        Node::ModuleNode { .. } => node.as_module_node().unwrap().body(),
        Node::SingletonClassNode { .. } => node.as_singleton_class_node().unwrap().body(),
        Node::BlockNode { .. } => node.as_block_node().unwrap().body(),
        _ => node.as_lambda_node().unwrap().body(),
    }
}
