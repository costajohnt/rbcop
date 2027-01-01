use crate::helpers::discourse as d;
use crate::prelude::*;

pub const NAME: &str = "Discourse/NoURIEscapeEncode";
pub static COP: NoUriEscapeEncode = NoUriEscapeEncode;
pub struct NoUriEscapeEncode;

const MSG: &str = "URI.escape, URI.encode, URI.unescape, URI.decode are deprecated and should not be used.";

impl Cop for NoUriEscapeEncode {
    fn kinds(&self) -> &'static [usize] {
        d::SEND_KINDS
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let Some(send) = d::on_send(cx, node) else { return };
        if send.is(&["escape", "encode", "unescape", "decode"]) && send.on_const("URI") {
            cx.add(send.range.0, send.range.1, MSG);
        }
    }
}
