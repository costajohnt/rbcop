use crate::prelude::*;

pub const NAME: &str = "Lint/TopLevelReturnWithArgument";
pub static COP: TopLevelReturnWithArgument = TopLevelReturnWithArgument;
pub struct TopLevelReturnWithArgument;

impl Cop for TopLevelReturnWithArgument {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::RETURN_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        // `arguments?`: those of a parenthesized first argument, none in `return()`.
        let first = node.as_return_node().unwrap().arguments().and_then(|a| a.arguments().iter().next());
        if first.is_none_or(|f| f.as_parentheses_node().is_some_and(|p| p.body().is_none())) {
            return;
        }
        if cx.ancestors.iter().any(|a| matches!(kind::of(a), kind::DEF_NODE | kind::BLOCK_NODE | kind::LAMBDA_NODE)) {
            return;
        }
        let l = node.location();
        let (s, e) = (l.start_offset(), l.end_offset());
        cx.add_fix(s, e, "Top level return with argument detected.", |c| c.replace(s, e, "return"));
    }
}
