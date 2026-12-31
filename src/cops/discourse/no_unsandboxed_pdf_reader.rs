use crate::helpers::discourse as d;
use crate::prelude::*;

pub const NAME: &str = "Discourse/NoUnsandboxedPdfReader";
pub static COP: NoUnsandboxedPdfReader = NoUnsandboxedPdfReader;
pub struct NoUnsandboxedPdfReader;

const MSG: &str = "Run `PDF::Reader` in a sandboxed subprocess via `Discourse::SafeExec.capture`.";

impl Cop for NoUnsandboxedPdfReader {
    fn kinds(&self) -> &'static [usize] {
        d::SEND_KINDS
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let Some(send) = d::on_send(cx, node) else { return };
        if send.is(&["new", "open"]) && send.receiver.as_ref().is_some_and(|r| d::is_const_in(r, "PDF", "Reader")) {
            cx.add(send.range.0, send.range.1, MSG);
        }
    }
}
