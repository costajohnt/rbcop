use crate::prelude::*;

pub const NAME: &str = "RSpec/EmptyLineAfterSharedInclusion";
pub static COP: EmptyLineAfterSharedInclusion = EmptyLineAfterSharedInclusion;
pub struct EmptyLineAfterSharedInclusion;

/// inclusion?: `include?`, or a modifier `if` / `unless` of one (conditional_inclusion?).
fn inclusion(l: &helpers::rspec::Language, node: &Node) -> bool {
    helpers::rspec::include_(l, node)
        || helpers::if_node::cond(node).is_some_and(|c| c.modifier())
            && helpers::rspec::branches(node)
                .is_some_and(|bs| bs.iter().flatten().any(|b| helpers::rspec::include_(l, b)))
}

impl Cop for EmptyLineAfterSharedInclusion {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let Some(call) = helpers::rspec::plain_block_call(node) else { return };
        let l = helpers::rspec::lang(cx);
        if !helpers::rspec::spec_group(&l, node) {
            return;
        }
        let body = helpers::rspec::parser_body(helpers::rspec::block_body(&call));
        let Some(children) = body.and_then(|b| helpers::rspec::begin_children(&b)) else { return };
        for (child, next) in children.iter().zip(children.iter().skip(1)) {
            if !inclusion(&l, child) || inclusion(&l, next) {
                continue;
            }
            if let Some((s, e)) = helpers::rspec::missing_separating_line(cx.src, child) {
                cx.add_fix(s, e, "Add an empty line after shared example inclusion.", |c| c.insert_after(e, e, "\n"));
            }
        }
    }
}
