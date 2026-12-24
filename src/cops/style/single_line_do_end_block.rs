use crate::prelude::*;
use crate::source::Source;
use ruby_prism::{InterpolatedStringNode, InterpolatedXStringNode, Location, StringNode, Visit, XStringNode};

pub const NAME: &str = "Style/SingleLineDoEndBlock";
pub static COP: SingleLineDoEndBlock = SingleLineDoEndBlock;
pub struct SingleLineDoEndBlock;

type Span = (usize, usize);

/// Parser `loc.expression` and `loc.heredoc_end` of the heredocs in a subtree.
#[derive(Default)]
struct Heredocs(Vec<(Span, Span)>);

impl Heredocs {
    fn add(&mut self, node: Node) {
        if let Some((opening, end, _)) = helpers::heredoc::parts(&node) {
            self.0.push((opening, end));
        }
    }
}

impl<'pr> Visit<'pr> for Heredocs {
    fn visit_string_node(&mut self, node: &StringNode<'pr>) {
        self.add(node.as_node());
    }
    fn visit_interpolated_string_node(&mut self, node: &InterpolatedStringNode<'pr>) {
        self.add(node.as_node());
        ruby_prism::visit_interpolated_string_node(self, node);
    }
    fn visit_x_string_node(&mut self, node: &XStringNode<'pr>) {
        self.add(node.as_node());
    }
    fn visit_interpolated_x_string_node(&mut self, node: &InterpolatedXStringNode<'pr>) {
        self.add(node.as_node());
        ruby_prism::visit_interpolated_x_string_node(self, node);
    }
}

/// `heredocs.max_by { |heredoc| heredoc.loc.heredoc_end.line }`: the `heredoc_end` of the first
/// heredoc ending on the last such line.
fn last_end(src: &Source, ends: impl Iterator<Item = Span>) -> Option<Span> {
    ends.fold(None::<Span>, |best, h| match best {
        Some(b) if src.line_of(b.0) >= src.line_of(h.0) => Some(b),
        _ => Some(h),
    })
}

fn span(l: &Location) -> Span {
    (l.start_offset(), l.end_offset())
}

impl Cop for SingleLineDoEndBlock {
    fn correctable(&self) -> bool {
        true
    }
    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE, kind::SUPER_NODE, kind::FORWARDING_SUPER_NODE, kind::LAMBDA_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        // (opening, closing, params, body, lambda)
        let (open, close, params, body, lambda) = if let Some(l) = node.as_lambda_node() {
            (l.opening_loc(), l.closing_loc(), l.parameters(), l.body(), true)
        } else {
            let block = match node {
                Node::CallNode { .. } => node.as_call_node().unwrap().block(),
                Node::SuperNode { .. } => node.as_super_node().unwrap().block(),
                _ => node.as_forwarding_super_node().unwrap().block().map(|b| b.as_node()),
            };
            let Some(b) = block.and_then(|b| b.as_block_node()) else { return };
            (b.opening_loc(), b.closing_loc(), b.parameters(), b.body(), false)
        };
        let src = cx.src;
        if open.as_slice() == b"{" || src.line_of(open.start_offset()) != src.line_of(close.start_offset()) {
            return;
        }
        let (start, end) = (node.location().start_offset(), node.location().end_offset());
        // `@config.for_enabled_cop('Layout/RedundantLineBreak')['InspectBlocks']`
        let rlb = cx.config.for_cop("Layout/RedundantLineBreak");
        if rlb.truthy("Enabled")
            && rlb.truthy("InspectBlocks")
            && helpers::check_single_line_suitability::suitable_as_single_line(cx, node, start, end)
        {
            return;
        }
        // `do_line`: `do` for numblock/itblock, empty args or a lambda literal; else the args.
        let do_line = match params.as_ref().and_then(|p| p.as_block_parameters_node()) {
            Some(bp) if !lambda && (bp.parameters().is_some() || bp.locals().iter().next().is_some()) => {
                span(&bp.location())
            }
            _ => span(&open),
        };
        let mut heredocs = Heredocs::default();
        if let Some(b) = &body {
            heredocs.visit(b);
        }
        let trailing = last_end(src, heredocs.0.iter().map(|h| h.1));
        // heredoc_opened_before_do
        let mut all = Heredocs::default();
        if let Some(root) = src.root.as_ref().filter(|_| src.text[..open.start_offset()].contains("<<")) {
            all.visit(root);
        }
        let before = |h: &&(Span, Span)| src.line_of(h.0.0) == src.line_of(start) && h.0.1 <= open.start_offset();
        let opened_before = last_end(src, all.0.iter().filter(before).map(|h| h.1));
        let close = span(&close);
        // code_after_end?
        let rest = helpers::ruby_string::strip(src.text[close.1..].split('\n').next().unwrap_or(""));
        let code_after_end = !rest.is_empty() && !rest.starts_with('#');
        let body = body.as_ref().map(|b| {
            let (s, e) = body_range(b);
            format!("\n{}", src.slice(s, e))
        });
        cx.add_fix(start, end, "Prefer multiline `do`...`end` block.", |c| {
            if let Some(h) = opened_before {
                // Code after the `end`, such as a method chain, would be left behind after the `do`.
                if code_after_end {
                    return;
                }
                c.remove(do_line.1, close.1);
                if let Some(body) = &body {
                    c.insert_after(h.0, h.1, body);
                }
                let last = trailing.unwrap_or(h);
                c.insert_after(last.0, last.1, "\nend");
                return;
            }
            c.insert_after(do_line.0, do_line.1, "\n");
            if let Some(h) = trailing {
                c.remove(close.0, close.1);
                c.insert_after(h.0, h.1, "\nend");
            } else {
                c.insert_before(close.0, close.1, "\n");
            }
        });
    }
}
