use crate::helpers::file_open_patterns::{is_sym_block_pass, mode_str, single_arg_block_send};
use crate::helpers::heredoc::Span;
use crate::helpers::node_types::range;
use crate::helpers::parser_parent::{is_top_const, parser_parent};
use crate::prelude::*;
use crate::source::Source;
use ruby_prism::{InterpolatedStringNode, InterpolatedXStringNode, StringNode, Visit, XStringNode};

pub const NAME: &str = "Style/FileWrite";
pub static COP: FileWrite = FileWrite;
pub struct FileWrite;

const MODES: &[&[u8]] = &[b"w", b"wt", b"wb", b"w+", b"w+t", b"w+b"];

/// Heredocs in a subtree as `(heredoc_body.begin_pos, heredoc_end.end_pos)`.
struct Heredocs<'s, 'a> {
    src: &'s Source<'a>,
    out: Vec<Span>,
}

impl Heredocs<'_, '_> {
    fn add(&mut self, node: &Node, first: Option<usize>) {
        let Some((_, (end_start, end_end), _)) = helpers::heredoc::parts(node) else { return };
        let begin = first.map_or(end_start, |f| self.src.line_start(self.src.line_of(f)));
        self.out.push((begin.min(end_start), end_end));
    }
}

impl<'pr> Visit<'pr> for Heredocs<'_, '_> {
    fn visit_string_node(&mut self, node: &StringNode<'pr>) {
        let c = node.content_loc();
        self.add(&node.as_node(), (!c.as_slice().is_empty()).then(|| c.start_offset()));
    }
    fn visit_x_string_node(&mut self, node: &XStringNode<'pr>) {
        let c = node.content_loc();
        self.add(&node.as_node(), (!c.as_slice().is_empty()).then(|| c.start_offset()));
    }
    fn visit_interpolated_string_node(&mut self, node: &InterpolatedStringNode<'pr>) {
        self.add(&node.as_node(), node.parts().iter().next().map(|p| p.location().start_offset()));
        ruby_prism::visit_interpolated_string_node(self, node);
    }
    fn visit_interpolated_x_string_node(&mut self, node: &InterpolatedXStringNode<'pr>) {
        self.add(&node.as_node(), node.parts().iter().next().map(|p| p.location().start_offset()));
        ruby_prism::visit_interpolated_x_string_node(self, node);
    }
}

/// The heredocs of a subtree, the node itself included, in pre-order.
pub fn heredocs(src: &Source, node: &Node) -> Vec<Span> {
    let mut h = Heredocs { src, out: Vec::new() };
    h.visit(node);
    h.out
}

/// `evidence(node)`: a `File.open` that writes one value, for the visited call and its ancestors.
struct Evidence<'pr> {
    filename: Node<'pr>,
    content: Node<'pr>,
    method: &'static str,
    /// The whole `write` call or block.
    write: Span,
    /// `replaced_range`
    replaced: Span,
}

fn evidence<'pr>(node: &Node<'pr>, ancestors: &[Node<'pr>]) -> Option<Evidence<'pr>> {
    let call = node.as_call_node()?;
    if method_name(&call) != "open" || is_csend(&call) || !call.receiver().is_some_and(|r| is_top_const(&r, "File")) {
        return None;
    }
    let mut args = send_args(&call);
    if args.len() == 3 && is_sym_block_pass(&args[2], "write") {
        args.pop();
    }
    let [_, mode] = args.as_slice() else { return None };
    let mode = mode_str(mode, MODES)?;
    let (write_call, write) = if call.block().is_some_and(|b| b.as_block_node().is_some()) {
        (single_arg_block_send(&call, "write")?, range(node))
    } else {
        let p = parser_parent(ancestors)?.as_call_node()?;
        if is_csend(&p) || method_name(&p) != "write" {
            return None;
        }
        let write = send_range(&p);
        (p, write)
    };
    let mut content = send_args(&write_call);
    if content.len() != 1 || content[0].as_splat_node().is_some() {
        return None;
    }
    Some(Evidence {
        filename: args.swap_remove(0),
        content: content.pop()?,
        method: if mode.ends_with(b"b") { "binwrite" } else { "write" },
        write,
        replaced: (call.message_loc()?.start_offset(), write.1),
    })
}

fn contains(outer: Span, inner: Span) -> bool {
    outer.0 <= inner.0 && inner.1 <= outer.1
}

/// What the correction needs from the whole file.
struct File<'pr> {
    stack: Vec<Node<'pr>>,
    /// The end of the corrected line.
    line_end: usize,
    /// The innermost node around `line_end` is a literal.
    inside_literal: bool,
    /// The `write` and `replaced_range` of every offense.
    offenses: Vec<(Span, Span)>,
}

impl<'pr> File<'pr> {
    fn enter(&mut self, node: &Node<'pr>) {
        let (s, e) = range(node);
        if s < self.line_end && self.line_end < e {
            // literal?
            self.inside_literal = match node {
                Node::ArrayNode { .. } => {
                    node.as_array_node().unwrap().opening_loc().is_some_and(|o| o.as_slice().starts_with(b"%"))
                }
                _ => matches!(
                    kind::of(node),
                    kind::STRING_NODE
                        | kind::INTERPOLATED_STRING_NODE
                        | kind::X_STRING_NODE
                        | kind::INTERPOLATED_X_STRING_NODE
                        | kind::REGULAR_EXPRESSION_NODE
                        | kind::INTERPOLATED_REGULAR_EXPRESSION_NODE
                        | kind::MATCH_LAST_LINE_NODE
                        | kind::INTERPOLATED_MATCH_LAST_LINE_NODE
                        | kind::SYMBOL_NODE
                        | kind::INTERPOLATED_SYMBOL_NODE
                ),
            };
        }
        if let Some(e) = evidence(node, &self.stack) {
            self.offenses.push((e.write, e.replaced));
        }
    }
}

impl<'pr> Visit<'pr> for File<'pr> {
    fn visit_branch_node_enter(&mut self, node: Node<'pr>) {
        self.enter(&node);
        self.stack.push(node);
    }
    fn visit_branch_node_leave(&mut self) {
        self.stack.pop();
    }
    fn visit_leaf_node_enter(&mut self, node: Node<'pr>) {
        self.enter(&node);
    }
}

/// The range to replace and its new source; None when the correction would lose a heredoc body or
/// overlap the correction of a later offense.
fn correction(src: &Source, e: &Evidence) -> Option<(Span, String)> {
    let root = src.root.as_ref()?;
    // removed_heredocs: opened in the arguments, with a body inside the replaced range.
    let arguments = [&e.filename, &e.content];
    let mut removed: Vec<Span> = arguments.iter().flat_map(|a| heredocs(src, a)).filter(|h| h.1 <= e.write.1).collect();
    removed.sort_by_key(|h| h.0);
    // foreign_heredoc_body?
    if heredocs(src, root).into_iter().any(|h| !removed.contains(&h) && contains(e.replaced, h)) {
        return None;
    }
    // restored_heredocs: not those inside another restored body or an argument's own source.
    let containers: Vec<Span> = arguments.iter().map(|a| range(a)).chain(removed.iter().copied()).collect();
    let restored: Vec<Span> =
        removed.into_iter().filter(|&h| !containers.iter().any(|&c| c != h && contains(c, h))).collect();
    let end = e.replaced.1;
    let line_end = src.text[end..].find('\n').map_or(src.text.len(), |i| end + i);
    let mut file = File { stack: Vec::new(), line_end, inside_literal: false, offenses: Vec::new() };
    file.visit(root);
    if !restored.is_empty() && file.inside_literal {
        return None;
    }
    let corrected = (e.replaced.0, if restored.is_empty() { end } else { line_end });
    // overlaps_later_replacement?
    if file.offenses.iter().any(|&(w, r)| w != e.write && corrected.0 < r.0 && r.0 < corrected.1) {
        return None;
    }
    let mut text = format!("{}({}, {})", e.method, node_text(&e.filename), node_text(&e.content));
    text.push_str(src.slice(end, corrected.1));
    for (b, t) in restored {
        text.push('\n');
        text.push_str(src.slice(b, t));
    }
    Some((corrected, text))
}

impl Cop for FileWrite {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE]
    }

    fn restrict_on_send(&self) -> &'static [&'static str] {
        &["open"]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let Some(e) = evidence(node, cx.ancestors) else { return };
        let correction = correction(cx.src, &e);
        cx.add_fix(e.write.0, e.write.1, format!("Use `File.{}`.", e.method), |c| {
            if let Some(((s, t), text)) = &correction {
                c.replace(*s, *t, text);
            }
        });
    }
}
