use crate::helpers::discourse as d;
use crate::prelude::*;

pub const NAME: &str = "Discourse/NoTlsVerificationBypass";
pub static COP: NoTlsVerificationBypass = NoTlsVerificationBypass;
pub struct NoTlsVerificationBypass;

/// `(sym {:verify :verify_peer :ssl_verify_peer :verify_hostname})`
fn is_option(cx: &Cx, node: &Node) -> bool {
    matches!(d::sym(cx, node).as_deref(), Some("verify" | "verify_peer" | "ssl_verify_peer" | "verify_hostname"))
}

/// comparison?: the parser parent is `(send _ {:== :!= :equal? :eql?} _)`.
fn is_compared(cx: &Cx) -> bool {
    helpers::parser_parent::parser_parent(cx.ancestors).and_then(|p| p.as_call_node()).is_some_and(|c| {
        !is_csend(&c) && matches!(method_name(&c), "==" | "!=" | "equal?" | "eql?") && send_args(&c).len() == 1
    })
}

impl Cop for NoTlsVerificationBypass {
    fn kinds(&self) -> &'static [usize] {
        static KINDS: LazyLock<Vec<usize>> =
            LazyLock::new(|| d::SEND_KINDS.iter().copied().chain([kind::CONSTANT_PATH_NODE, kind::ASSOC_NODE]).collect());
        &KINDS
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let (range, disables) = if let Some(pair) = node.as_assoc_node() {
            let off = is_option(cx, &pair.key()) && pair.value().as_false_node().is_some();
            (helpers::node_types::range(node), off)
        } else if node.as_constant_path_node().is_some() {
            let verify_none = d::const_scope(node, "VERIFY_NONE").is_some_and(|s| d::is_const_in(&s, "OpenSSL", "SSL"));
            let off = verify_none && !d::is_assigned_const(cx.ancestors, node) && !is_compared(cx);
            (helpers::node_types::range(node), off)
        } else {
            let Some(send) = d::on_send(cx, node) else { return };
            let is_false = |n: &Node| n.as_false_node().is_some();
            let off = match send.args.as_slice() {
                [v] => send.is(&["verify_hostname="]) && is_false(v),
                [k, v] => send.is(&["[]="]) && is_option(cx, k) && is_false(v),
                _ => false,
            };
            (send.range, off)
        };
        if disables {
            cx.add(range.0, range.1, "Do not disable TLS certificate or hostname verification.");
        }
    }
}
