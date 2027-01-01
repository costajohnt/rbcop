use crate::helpers::discourse as d;
use crate::prelude::*;

pub const NAME: &str = "Discourse/OnlyTopLevelMultisiteSpecs";
pub static COP: OnlyTopLevelMultisiteSpecs = OnlyTopLevelMultisiteSpecs;
pub struct OnlyTopLevelMultisiteSpecs;

impl Cop for OnlyTopLevelMultisiteSpecs {
    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let Some((call, _)) = d::plain_block(node) else { return };
        if !d::is_top_level(cx.ancestors) && d::is_multisite_describe(cx, &call) {
            let (s, e) = helpers::node_types::range(node);
            cx.add(s, e, "Use `type: :multisite` only on a top-level `describe`");
        }
    }
}
