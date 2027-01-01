use crate::helpers::discourse as d;
use crate::prelude::*;

pub const NAME: &str = "Discourse/Plugins/UseRequireRelative";
pub static COP: UseRequireRelative = UseRequireRelative;
pub struct UseRequireRelative;

impl Cop for UseRequireRelative {
    fn kinds(&self) -> &'static [usize] {
        d::SEND_KINDS
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let Some(send) = d::on_send(cx, node) else { return };
        if send.bare() && send.is(&["load"]) && send.args.len() == 1 {
            cx.add(send.range.0, send.range.1, "Use `require_relative` instead of `load`.");
        }
    }
}
