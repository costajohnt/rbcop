use crate::helpers::graphql::{argument_name, correct_order, declaration, swap_range, walk};
use crate::helpers::node_types::plain_block_params;
use crate::helpers::heredoc::Span;
use crate::prelude::*;

pub const NAME: &str = "GraphQL/OrderedArguments";
pub static COP: OrderedArguments = OrderedArguments;
pub struct OrderedArguments;

impl Cop for OrderedArguments {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::CLASS_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let t = cx.src.target_ruby;
        let src = cx.src;
        // (name, range, declaration): an argument with a block is the block
        let mut decls: Vec<(String, Span, Span)> = Vec::new();
        walk(node, &mut |n, _| {
            let Some(call) = n.as_call_node() else { return };
            let Some(name) = argument_name(&call, t) else { return };
            let block = call.block().and_then(|b| b.as_block_node()).is_some_and(|b| plain_block_params(b.parameters()));
            let range = if block { helpers::node_types::range(n) } else { send_range(&call) };
            decls.push((name, range, declaration(src, n, range)));
        });
        for pair in decls.windows(2) {
            let ((pname, prange, pdecl), (cname, crange, cdecl)) = (&pair[0], &pair[1]);
            if src.line_of(prange.1) + 1 != src.line_of(crange.0) || correct_order(cx.cfg, pname, cname) {
                continue;
            }
            let msg = format!(
                "Arguments should be sorted in an alphabetical order within their section. Field `{cname}` should appear before `{pname}`."
            );
            let (cdecl, pdecl) = (*cdecl, *pdecl);
            cx.add_fix(crange.0, crange.1, msg, |c| swap_range(c, src, cdecl, pdecl));
        }
    }
}
