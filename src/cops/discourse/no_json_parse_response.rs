use crate::helpers::discourse as d;
use crate::prelude::*;

pub const NAME: &str = "Discourse/NoJsonParseResponse";
pub static COP: NoJsonParseResponse = NoJsonParseResponse;
pub struct NoJsonParseResponse;

impl Cop for NoJsonParseResponse {
    fn kinds(&self) -> &'static [usize] {
        d::SEND_KINDS
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let Some(send) = d::on_send(cx, node) else { return };
        // `(send (const {cbase nil?} :JSON) :parse (send (send nil? :response) :body))`
        let response_body = |arg: &Node| {
            helpers::rspec::plain_send(arg, "body").is_some_and(|c| {
                send_args(&c).is_empty() && c.receiver().is_some_and(|r| helpers::rspec::bare_send(&r, "response").is_some())
            })
        };
        if send.is(&["parse"])
            && send.receiver.as_ref().is_some_and(|r| helpers::parser_parent::is_top_const(r, "JSON"))
            && matches!(send.args.as_slice(), [a] if response_body(a))
        {
            let msg = "Use `response.parsed_body` instead of `JSON.parse(response.body)` in specs.";
            cx.add(send.range.0, send.range.1, msg);
        }
    }
}
