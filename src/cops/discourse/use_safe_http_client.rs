use crate::helpers::discourse as d;
use crate::prelude::*;

pub const NAME: &str = "Discourse/UseSafeHttpClient";
pub static COP: UseSafeHttpClient = UseSafeHttpClient;
pub struct UseSafeHttpClient;

const MSG: &str = "Use `FinalDestination::HTTP` for outbound HTTP requests.";

/// Constants under Faraday / Excon that make no request (`integration_constant?`).
const INTEGRATION: &[&str] = &["Adapter", "Logging", "Error", "TimeoutError", "ConnectionFailed", "SSLError"];

fn on_const(cx: &mut Cx, node: &Node) {
    if d::is_assigned_const(cx.ancestors, node) {
        return;
    }
    let direct = ["Faraday", "Excon"].iter().any(|n| helpers::parser_parent::is_top_const(node, n));
    if !direct && !d::is_const_in(node, "Net", "HTTP") {
        return;
    }
    let (parent, outer) = match cx.ancestors.split_last() {
        Some((p, outer)) => (Some(p), outer),
        None => (None, cx.ancestors),
    };
    let integration = parent.is_some_and(|p| {
        p.as_constant_path_node().is_some()
            && !d::is_assigned_const(outer, p)
            && d::const_short_name(p).is_some_and(|n| INTEGRATION.contains(&n.as_str()))
    });
    if !(direct && integration) {
        let (s, e) = helpers::node_types::range(node);
        cx.add(s, e, MSG);
    }
}

/// uri_open?: `URI.open(...)`, `URI.parse(...).open(...)`, `URI(...).open(...)`.
fn opens_uri(send: &d::Send) -> bool {
    let is_uri = |n: &Node| helpers::parser_parent::is_top_const(n, "URI");
    send.is(&["open"])
        && send.receiver.as_ref().is_some_and(|r| {
            is_uri(r)
                || helpers::rspec::nil_send(r, "URI").is_some()
                || ["parse", "join"].iter().any(|m| {
                    helpers::rspec::plain_send(r, m).and_then(|c| c.receiver()).is_some_and(|c| is_uri(&c))
                })
        })
}

impl Cop for UseSafeHttpClient {
    fn kinds(&self) -> &'static [usize] {
        static KINDS: LazyLock<Vec<usize>> = LazyLock::new(|| {
            d::SEND_KINDS.iter().copied().chain([kind::CONSTANT_READ_NODE, kind::CONSTANT_PATH_NODE]).collect()
        });
        &KINDS
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        if matches!(node, Node::ConstantReadNode { .. } | Node::ConstantPathNode { .. }) {
            return on_const(cx, node);
        }
        let Some(send) = d::on_send(cx, node) else { return };
        // `(send nil? :require (str {"open-uri" "excon" "faraday"}))`
        let client_require = send.bare()
            && send.is(&["require"])
            && matches!(send.args.as_slice(), [a] if matches!(helpers::rails::str_value(a).as_deref(), Some("open-uri" | "excon" | "faraday")));
        if client_require || opens_uri(&send) {
            cx.add(send.range.0, send.range.1, MSG);
        }
    }
}
