use crate::helpers::discourse as d;
use crate::prelude::*;

pub const NAME: &str = "Discourse/TimeEqMatcher";
pub static COP: TimeEqMatcher = TimeEqMatcher;
pub struct TimeEqMatcher;

impl Cop for TimeEqMatcher {
    fn kinds(&self) -> &'static [usize] {
        d::SEND_KINDS
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        use crate::helpers::rspec::{nil_send, send_call};
        let Some(send) = d::on_send(cx, node) else { return };
        // `(send nil? :expect (send ... #timestamp_suffix?))`: the inner send's last child is its
        // name, so it has no arguments.
        let timestamp = |n: &Node| {
            send_call(n).is_some_and(|c| !is_csend(&c) && send_args(&c).is_empty() && method_name(&c).ends_with("_at"))
        };
        let expects = |r: &Node| {
            nil_send(r, "expect").is_some_and(|c| matches!(send_args(&c).as_slice(), [a] if timestamp(a)))
        };
        // `(send nil? :eq #not_nil?)`
        let eq = |n: &Node| {
            nil_send(n, "eq").is_some_and(|c| matches!(send_args(&c).as_slice(), [a] if a.as_nil_node().is_none()))
        };
        if send.is(&["to", "not_to", "to_not"])
            && send.receiver.as_ref().is_some_and(expects)
            && matches!(send.args.as_slice(), [a] if eq(a))
        {
            cx.add(send.range.0, send.range.1, "Use eq_time when testing timestamps");
        }
    }
}
