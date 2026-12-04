use crate::helpers::node_types::plain_block_params;
use crate::prelude::*;

pub const NAME: &str = "GraphQL/LegacyDsl";
pub static COP: LegacyDsl = LegacyDsl;
pub struct LegacyDsl;

impl Cop for LegacyDsl {
    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE]
    }

    fn restrict_on_send(&self) -> &'static [&'static str] {
        &["define"]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let call = node.as_call_node().unwrap();
        if is_csend(&call) {
            return;
        }
        let Some(block) = call.block().and_then(|b| b.as_block_node()) else {
            // `node.parent.block_type?` raises on a send with no parent (the whole file).
            if crate::helpers::parser_parent::parser_parent(cx.ancestors).is_none() {
                crate::runner::cop_error_at(NAME, cx.src, crate::runner::visiting());
            }
            return;
        };
        // (block (send (const (const nil? :GraphQL) _) :define) ...)
        let receiver = call.receiver().and_then(|r| r.as_constant_path_node()).is_some_and(|p| {
            p.parent().and_then(|g| g.as_constant_read_node()).is_some_and(|g| g.name().as_slice() == b"GraphQL")
        });
        if receiver && send_args(&call).is_empty() && plain_block_params(block.parameters()) {
            let loc = node.location();
            cx.add(
                loc.start_offset(),
                loc.end_offset(),
                "Avoid using legacy based type-based definitions. Use class-based definitions instead.",
            );
        }
    }
}
