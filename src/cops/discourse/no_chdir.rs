use crate::helpers::discourse as d;
use crate::prelude::*;

pub const NAME: &str = "Discourse/NoChdir";
pub static COP: NoChdir = NoChdir;
pub struct NoChdir;

const MSG: &str = "Chdir is not thread safe.";

impl Cop for NoChdir {
    fn kinds(&self) -> &'static [usize] {
        d::SEND_KINDS
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let Some(send) = d::on_send(cx, node) else { return };
        if (send.is(&["chdir"]) && send.on_const("Dir")) || (send.is(&["cd"]) && send.on_const("FileUtils")) {
            cx.add(send.range.0, send.range.1, MSG);
        }
    }
}
