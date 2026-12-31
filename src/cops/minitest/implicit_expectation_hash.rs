use crate::prelude::*;
use helpers::minitest::range;

pub const NAME: &str = "Minitest/ImplicitExpectationHash";
pub static COP: ImplicitExpectationHash = ImplicitExpectationHash;
pub struct ImplicitExpectationHash;

const MSG: &str = "Wrap the expected hash in braces; without them, it is passed as keyword arguments.";
const MSG_DOUBLE_SPLAT: &str =
    "Pass the expected hash without `**`; with it, it is passed as keyword arguments.";

impl Cop for ImplicitExpectationHash {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let call = node.as_call_node().unwrap();
        if call.receiver().is_none()
            || !matches!(method_name(&call), "must_equal" | "wont_equal" | "must_be_same_as" | "wont_be_same_as")
        {
            return;
        }
        let args = send_args(&call);
        let [only] = args.as_slice() else { return };
        let Some(hash) = only.as_keyword_hash_node() else { return };
        let (s, e) = range(only);
        let elements: Vec<Node> = hash.elements().iter().collect();
        // `(hash (kwsplat $_))`; an anonymous `**` is another node.
        if let [one] = elements.as_slice()
            && let Some(expected) = one.as_assoc_splat_node().and_then(|a| a.value())
        {
            cx.add_fix(s, e, MSG_DOUBLE_SPLAT, |c| c.replace(s, e, node_text(&expected)));
            return;
        }
        let parenthesized = call.closing_loc().is_some_and(|l| l.as_slice() == b")");
        let selector_end = call.message_loc().unwrap().end_offset();
        cx.add_fix(s, e, MSG, |c| {
            if parenthesized {
                c.wrap(s, e, "{", "}");
            } else {
                // Without parentheses, `must_equal {a: 1}` would be parsed as a block.
                c.replace(selector_end, s, "({");
                c.insert_after(s, e, "})");
            }
        });
    }
}
