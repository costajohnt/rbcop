use crate::helpers::discourse as d;
use crate::prelude::*;

pub const NAME: &str = "Discourse/NoDirectMultisiteManipulation";
pub static COP: NoDirectMultisiteManipulation = NoDirectMultisiteManipulation;
pub struct NoDirectMultisiteManipulation;

const MSG: &str = "Use `type: :multisite` example setting instead of modifying `Rails.configuration.multisite`.";

impl Cop for NoDirectMultisiteManipulation {
    fn kinds(&self) -> &'static [usize] {
        d::SEND_KINDS
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let Some(send) = d::on_send(cx, node) else { return };
        if send.is(&["multisite="])
            && send.args.len() == 1
            && send.receiver.as_ref().and_then(|r| helpers::rspec::plain_send(r, "configuration")).is_some_and(|c| {
                send_args(&c).is_empty() && c.receiver().is_some_and(|r| d::is_bare_const(&r, "Rails"))
            }) {
            cx.add(send.range.0, send.range.1, MSG);
        }
    }
}
