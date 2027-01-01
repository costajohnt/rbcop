use crate::helpers::discourse as d;
use crate::prelude::*;

pub const NAME: &str = "Discourse/NoNetHttpSettingsInStartBlock";
pub static COP: NoNetHttpSettingsInStartBlock = NoNetHttpSettingsInStartBlock;
pub struct NoNetHttpSettingsInStartBlock;

const CONNECTION_SETTINGS: &[&str] = &[
    "ca_file=", "ca_path=", "cert=", "cert_store=", "ciphers=", "extra_chain_cert=", "ipaddr=", "key=", "local_host=",
    "local_port=", "max_version=", "min_version=", "open_timeout=", "ssl_timeout=", "ssl_version=", "use_ssl=",
    "verify_callback=", "verify_depth=", "verify_hostname=", "verify_mode=",
];

/// `(const _ :HTTP)`
fn is_http(node: &Node) -> bool {
    d::const_short_name(node).as_deref() == Some("HTTP")
}

/// `(args (arg $_) ...)`: the first block parameter, when it is a plain required one.
fn first_arg(block: &ruby_prism::BlockNode) -> Option<Vec<u8>> {
    let params = block.parameters()?.as_block_parameters_node()?.parameters()?;
    let first = parameter_nodes(&params).into_iter().next()?;
    Some(first.as_required_parameter_node()?.name().as_slice().to_vec())
}

impl Cop for NoNetHttpSettingsInStartBlock {
    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let Some((call, block)) = d::plain_block(node) else { return };
        if method_name(&call) != "start"
            || !call.receiver().is_some_and(|r| {
                is_http(&r) || helpers::rspec::plain_send(&r, "new").and_then(|c| c.receiver()).is_some_and(|c| is_http(&c))
            })
        {
            return;
        }
        let (Some(http), Some(body)) = (first_arg(&block), block.body()) else { return };
        for n in helpers::thread_safety::each_node(&body) {
            // each_node(:send): not `&.`
            if n.as_call_node().is_some_and(|c| is_csend(&c)) || n.as_call_target_node().is_some_and(|c| c.is_safe_navigation()) {
                continue;
            }
            let Some(send) = d::any_send(&n).filter(|s| s.is(CONNECTION_SETTINGS)) else { continue };
            if send.receiver.as_ref().and_then(helpers::node_types::lvar_name) != Some(&http[..]) {
                continue;
            }
            let setting = String::from_utf8_lossy(&send.name[..send.name.len() - 1]).into_owned();
            cx.add(
                send.range.0,
                send.range.1,
                format!("`{setting}` set inside the `start` block only applies to reconnections. Pass it as an option to `start` instead."),
            );
        }
    }
}
