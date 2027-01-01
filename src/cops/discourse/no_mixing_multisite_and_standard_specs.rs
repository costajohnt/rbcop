use crate::helpers::discourse as d;
use crate::prelude::*;

pub const NAME: &str = "Discourse/NoMixingMultisiteAndStandardSpecs";
pub static COP: NoMixingMultisiteAndStandardSpecs = NoMixingMultisiteAndStandardSpecs;
pub struct NoMixingMultisiteAndStandardSpecs;

impl Cop for NoMixingMultisiteAndStandardSpecs {
    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let Some((call, _)) = d::plain_block(node) else { return };
        if !d::is_top_level(cx.ancestors) || !d::is_describe(&call) {
            return;
        }
        // @describes: whether the file's first kind of describe is a multisite one.
        let multisite = d::is_multisite_describe(cx, &call);
        if *cx.state::<Option<bool>>().get_or_insert(multisite) != multisite {
            let (s, e) = helpers::node_types::range(node);
            let msg = "Do not mix multisite and standard specs. Consider moving multisite describes to a separate file.";
            cx.add(s, e, msg);
        }
    }
}
