use crate::helpers::discourse as d;
use crate::prelude::*;

pub const NAME: &str = "Discourse/NoTimeNewWithoutArgs";
pub static COP: NoTimeNewWithoutArgs = NoTimeNewWithoutArgs;
pub struct NoTimeNewWithoutArgs;

const MSG: &str = "Use `Time.zone.now` instead of `Time.new` without arguments.";

impl Cop for NoTimeNewWithoutArgs {
    fn kinds(&self) -> &'static [usize] {
        d::SEND_KINDS
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let Some(send) = d::on_send(cx, node) else { return };
        if send.is(&["new"]) && send.on_const("Time") && send.args.is_empty() {
            cx.add(send.range.0, send.range.1, MSG);
        }
    }
}
