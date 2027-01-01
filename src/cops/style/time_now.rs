use crate::helpers::parser_parent::is_top_const;
use crate::prelude::*;

pub const NAME: &str = "Style/TimeNow";
pub static COP: TimeNow = TimeNow;
pub struct TimeNow;

impl Cop for TimeNow {
    fn correctable(&self) -> bool {
        true
    }
    // Parser's op_asgn/or_asgn/and_asgn hold a `send` where Prism has dedicated call nodes.
    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE, kind::CALL_OPERATOR_WRITE_NODE, kind::CALL_OR_WRITE_NODE, kind::CALL_AND_WRITE_NODE]
    }

    fn restrict_on_send(&self) -> &'static [&'static str] {
        &["new"]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        // `(call (const {nil? cbase} :Time) :new)`
        let (receiver, sel, end) = if let Some(call) = node.as_call_node() {
            if method_name(&call) != "new" || !send_args(&call).is_empty() {
                return;
            }
            (call.receiver(), call.message_loc(), Some(send_range(&call).1))
        } else {
            let (receiver, name, sel) = if let Some(c) = node.as_call_operator_write_node() {
                (c.receiver(), c.read_name(), c.message_loc())
            } else if let Some(c) = node.as_call_or_write_node() {
                (c.receiver(), c.read_name(), c.message_loc())
            } else {
                let c = node.as_call_and_write_node().unwrap();
                (c.receiver(), c.read_name(), c.message_loc())
            };
            if name.as_slice() != b"new" {
                return;
            }
            (receiver, sel, None)
        };
        let (Some(receiver), Some(sel)) = (receiver, sel) else { return };
        if !is_top_const(&receiver, "Time") {
            return;
        }
        let (s, e) = (receiver.location().start_offset(), end.unwrap_or(sel.end_offset()));
        let sel_start = sel.start_offset();
        cx.add_fix(s, e, "Prefer `Time.now` over `Time.new` to retrieve the current time.", |c| {
            c.replace(sel_start, e, "now")
        });
    }
}
