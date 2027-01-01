use crate::helpers::discourse as d;
use crate::prelude::*;

pub const NAME: &str = "Discourse/UseSafeZipReader";
pub static COP: UseSafeZipReader = UseSafeZipReader;
pub struct UseSafeZipReader;

impl Cop for UseSafeZipReader {
    fn kinds(&self) -> &'static [usize] {
        d::SEND_KINDS
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let Some(send) = d::on_send(cx, node) else { return };
        let Some(recv) = &send.receiver else { return };
        // `(hash <$(pair (sym :create) (true)) ...>)`
        let creates = |arg: &Node| {
            d::pairs(arg).iter().any(|p| d::is_sym(cx, &p.key(), "create") && p.value().as_true_node().is_some())
        };
        let input_stream = send.is(&["open", "new"]) && d::is_const_in(recv, "Zip", "InputStream");
        let file = send.is(&["open", "foreach", "new", "open_buffer"]) && d::is_const_in(recv, "Zip", "File");
        if input_stream || (file && !send.args.iter().any(creates)) {
            cx.add(send.range.0, send.range.1, "Use `Compression::SafeZipReader.open` for reading ZIP archives.");
        }
    }
}
