use crate::helpers::code_length::{Measured, check};
use crate::helpers::graphql::{is_bare, sym_value};
use crate::prelude::*;

pub const NAME: &str = "GraphQL/ResolverMethodLength";
pub static COP: ResolverMethodLength = ResolverMethodLength;
pub struct ResolverMethodLength;

impl Cop for ResolverMethodLength {
    fn kinds(&self) -> &'static [usize] {
        &[kind::DEF_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let def = node.as_def_node().unwrap();
        let name = String::from_utf8_lossy(def.name().as_slice()).into_owned();
        if cx.cfg.strings("ExcludedMethods").contains(&name) {
            return;
        }
        // field_is_defined?: `node.parent.children` holds a `(send nil? :field (sym $...) ...)` naming it.
        let Some(parent) = helpers::parser_parent::parser_parent(cx.ancestors) else {
            return crate::runner::cop_error_at(NAME, cx.src, crate::runner::visiting());
        };
        // shortcut: only a statement list's children are searched; a field call can hardly be
        // the direct child of anything else that also holds a def.
        let Some(stmts) = parent.as_statements_node() else { return };
        let t = cx.src.target_ruby;
        let defined = stmts.body().iter().any(|n| {
            n.as_call_node().is_some_and(|c| {
                is_bare(&c, "field")
                    && c.block().and_then(|b| b.as_block_node()).is_none()
                    && send_args(&c).first().and_then(|a| sym_value(a, t)).is_some_and(|v| v == name)
            })
        });
        if !defined {
            return;
        }
        let loc = node.location();
        let range = (loc.start_offset(), loc.end_offset());
        check(cx, Measured::Body { root: node, body: def.body() }, range, range, |len, max| {
            format!("ResolverMethod has too many lines. [{len}/{max}]")
        });
    }
}
