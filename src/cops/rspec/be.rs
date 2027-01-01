use crate::prelude::*;

pub const NAME: &str = "RSpec/Be";
pub static COP: Be = Be;
pub struct Be;

/// check_block: a block given to `be` (`be(&:x)`, `be { }`), looking through `all(...)` and
/// compound matchers (`a.and b`, `a | b`).
fn check_block(cx: &mut Cx, matcher: &Node) {
    let Some(call) = matcher.as_call_node() else { return };
    // be_with_block: {$(send nil? :be block_pass) (any_block $(send nil? :be) ...)}
    let no_args = call.arguments().is_none();
    if call.receiver().is_none() && method_name(&call) == "be" && no_args && call.block().is_some() {
        let sel = call.message_loc().unwrap();
        cx.add(sel.start_offset(), sel.end_offset(), "`be` ignores this block. Use `satisfy` instead.");
        return;
    }
    // all_matcher? `(send nil? :all _)` or compound_expectation? `(send !nil? {:and :or :& :|} _)`
    if helpers::rspec::block_of(&call).is_some() || is_csend(&call) {
        return;
    }
    let args = send_args(&call);
    let name = method_name(&call);
    let through = match call.receiver() {
        None => name == "all",
        Some(_) => matches!(name, "and" | "or" | "&" | "|"),
    };
    if !through || args.len() != 1 {
        return;
    }
    if let Some(r) = call.receiver() {
        check_block(cx, &r);
    }
    check_block(cx, &args[0]);
}

impl Cop for Be {
    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let call = node.as_call_node().unwrap();
        if is_csend(&call) || !helpers::rspec::is_runner(method_name(&call)) {
            return;
        }
        let args = send_args(&call);
        // (send _ #Runners.all $(send nil? :be))
        if let [arg] = &args[..]
            && let Some(be) = helpers::rspec::bare_send(arg, "be")
        {
            let sel = be.message_loc().unwrap();
            cx.add(sel.start_offset(), sel.end_offset(), "Don't use `be` without an argument.");
        }
        if let Some(first) = args.first() {
            check_block(cx, first);
        }
    }
}
