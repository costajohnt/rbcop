use crate::helpers::discourse as d;
use crate::prelude::*;

pub const NAME: &str = "Discourse/NoMockingJobs";
pub static COP: NoMockingJobs = NoMockingJobs;
pub struct NoMockingJobs;

const MSG: &str = "Use the test helpers provided by Sidekiq instead of mocking `Jobs.expects(:enqueue)`.";

impl Cop for NoMockingJobs {
    fn kinds(&self) -> &'static [usize] {
        d::SEND_KINDS
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let Some(send) = d::on_send(cx, node) else { return };
        if send.is(&["expects"])
            && send.on_const("Jobs")
            && matches!(send.args.as_slice(), [a] if matches!(d::sym(cx, a).as_deref(), Some("enqueue" | "enqueue_in"))) {
            cx.add(send.range.0, send.range.1, MSG);
        }
    }
}
