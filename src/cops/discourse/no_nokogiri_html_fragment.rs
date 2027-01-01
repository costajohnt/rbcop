use crate::helpers::discourse as d;
use crate::prelude::*;

pub const NAME: &str = "Discourse/NoNokogiriHtmlFragment";
pub static COP: NoNokogiriHtmlFragment = NoNokogiriHtmlFragment;
pub struct NoNokogiriHtmlFragment;

const MSG: &str = "Nokogiri::HTML.fragment is deprecated and should not be used.";

impl Cop for NoNokogiriHtmlFragment {
    fn kinds(&self) -> &'static [usize] {
        d::SEND_KINDS
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let Some(send) = d::on_send(cx, node) else { return };
        if send.is(&["fragment"])
            && send.receiver.as_ref().and_then(|r| d::const_scope(r, "HTML")).is_some_and(|s| d::is_bare_const(&s, "Nokogiri")) {
            cx.add(send.range.0, send.range.1, MSG);
        }
    }
}
