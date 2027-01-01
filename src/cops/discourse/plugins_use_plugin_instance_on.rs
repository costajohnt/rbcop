use crate::helpers::discourse as d;
use crate::prelude::*;

pub const NAME: &str = "Discourse/Plugins/UsePluginInstanceOn";
pub static COP: UsePluginInstanceOn = UsePluginInstanceOn;
pub struct UsePluginInstanceOn;

impl Cop for UsePluginInstanceOn {
    fn kinds(&self) -> &'static [usize] {
        d::SEND_KINDS
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let Some(send) = d::on_send(cx, node) else { return };
        if !(send.is(&["on"]) && send.on_const("DiscourseEvent") && send.args.len() == 1) {
            return;
        }
        let msg = if d::in_plugin_rb(cx) {
            "Use `on` instead of `DiscourseEvent.on` as the latter will listen to events even if the plugin is disabled."
        } else {
            "Don’t call `DiscourseEvent.on` outside `plugin.rb`."
        };
        cx.add(send.range.0, send.range.1, msg);
    }
}
