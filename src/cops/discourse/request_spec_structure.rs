use crate::helpers::discourse as d;
use crate::prelude::*;
use ruby_prism::CallNode;

pub const NAME: &str = "Discourse/RequestSpecStructure";
pub static COP: RequestSpecStructure = RequestSpecStructure;
pub struct RequestSpecStructure;

const CONTROLLER_MSG: &str = "Match the file path and outermost group to one controller, such as `Admin::UsersController` in `spec/requests/admin/users_controller_spec.rb`. Move API documentation specs to `spec/api`, and other specs that do not test one controller to `spec/integration`.";
const ACTION_MSG: &str = "Name this group after one controller action, such as `describe \"#show\"`. Put scenarios inside the group for their action.";

/// action_group?: `(any_block (send _ _ (str /\A#\w+\z/) {hash sym}*) ...)`
fn is_action_group(cx: &Cx, call: &CallNode) -> bool {
    static ACTION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\A#[A-Za-z0-9_]+\z").unwrap());
    let args = send_args(call);
    let Some((first, rest)) = args.split_first() else { return false };
    helpers::rails::str_value(first).is_some_and(|s| ACTION.is_match(&s))
        && rest.iter().all(|a| helpers::node_types::is_hash(a) || d::sym(cx, a).is_some())
}

/// mirrored_controller: the controller path the spec's own path names, when that controller exists
/// in the app, or in Discourse core for a plugin under its `plugins/`.
fn mirrored_controller(cx: &Cx) -> Option<String> {
    static SPEC: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\A(.+_controller)(?:_multisite)?_spec\.rb\z").unwrap());
    static PLUGIN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"/plugins/[^/]+\z").unwrap());
    let path = cx.src.absolute_path();
    let (app_root, spec_path) = path.split_once("/spec/requests/")?;
    let controller = SPEC.captures(spec_path)?.get(1)?.as_str();
    [app_root, &PLUGIN.replace(app_root, "")]
        .iter()
        .any(|root| std::path::Path::new(&format!("{root}/app/controllers/{controller}.rb")).exists())
        .then(|| controller.to_string())
}

/// mirrors_controller?: the group describes that controller by its full name.
fn mirrors_controller(cx: &Cx, call: &CallNode) -> bool {
    let Some(name) = send_args(call).first().and_then(helpers::const_name::const_name) else { return false };
    mirrored_controller(cx)
        .is_some_and(|c| name.replace("::", "/").to_lowercase() == c.replace('_', "").to_lowercase())
}

impl Cop for RequestSpecStructure {
    fn kinds(&self) -> &'static [usize] {
        &[kind::PROGRAM_NODE, kind::CALL_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let Some(call) = node.as_call_node() else { return d::on_new_investigation(cx) };
        if helpers::rspec::block_of(&call).is_none() || !helpers::rspec::rspec_recv(&call) {
            return;
        }
        let l = d::language(cx);
        if !helpers::rspec::example_group(&l, node) {
            return;
        }
        let enclosing: Vec<CallNode> = helpers::thread_safety::parser_ancestors(cx.ancestors)
            .iter()
            .filter_map(|a| a.block_call())
            .filter(|c| helpers::rspec::spec_group(&l, &c.as_node()))
            .collect();
        let msg = match enclosing.as_slice() {
            [] if !mirrors_controller(cx, &call) => CONTROLLER_MSG,
            // controller_group?
            [group]
                if helpers::rspec::example_group(&l, &group.as_node())
                    && send_args(group)
                        .first()
                        .and_then(d::const_short_name)
                        .is_some_and(|n| n.ends_with("Controller"))
                    && !is_action_group(cx, &call) =>
            {
                ACTION_MSG
            }
            _ => return,
        };
        let (s, e) = send_range(&call);
        cx.add(s, e, msg);
    }
}
