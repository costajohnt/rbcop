use crate::helpers::discourse as d;
use crate::prelude::*;
use ruby_prism::ClassNode;
use std::path::{Path, PathBuf};

pub const NAME: &str = "Discourse/Plugins/CallRequiresPlugin";
pub static COP: CallRequiresPlugin = CallRequiresPlugin;
pub struct CallRequiresPlugin;

/// requires_plugin_present?: the class body calls `requires_plugin X`.
fn requires_plugin(class: &ClassNode) -> bool {
    d::class_body_has(class, |n| {
        helpers::rspec::nil_send(n, "requires_plugin").is_some_and(|c| send_args(&c).len() == 1)
    })
}

/// The parser settings a parent controller is read with: the inspected file's.
#[derive(Clone, Copy)]
struct Target {
    version: &'static str,
    legacy: Option<f64>,
}

/// base_controller_path: the parent class's file, looked for from the controller's directory up
/// (not in the root).
fn parent_path(class: &ClassNode, path: &Path) -> Option<PathBuf> {
    let name = class.superclass().and_then(|s| helpers::const_name::const_name(&s))?;
    if d::blank(&name) {
        return None;
    }
    let file = format!("{}.rb", helpers::inflector::underscore(&name));
    path.ancestors().skip(1).take_while(|dir| dir.parent().is_some()).map(|dir| dir.join(&file)).find(|p| p.exists())
}

/// requires_plugin_present_in_parent_classes: running this cop on the parent's file finds nothing.
/// A file that does not parse has no offenses. Nor has one with the text `rubocop` in it: RuboCop
/// looks for directives there without the registry that takes, and the cop error is dropped with
/// the offense.
fn required_by_parent(class: &ClassNode, path: &Path, target: Target, seen: &mut Vec<PathBuf>) -> bool {
    let Some(parent) = parent_path(class, path) else { return false };
    // RuboCop reads the files of a cycle (`Admin::UsersController < UsersController` finds itself in
    // admin/) until its stack overflows, which ends the run; here it is this cop's error.
    if seen.contains(&parent) {
        panic!("stack level too deep");
    }
    let Ok(bytes) = std::fs::read(&parent) else { panic!("cannot read {}", parent.display()) };
    let text = crate::source::raw_text(&bytes).replace("\r\n", "\n");
    let mut buf = Vec::new();
    let Some(parsed) = helpers::reparsed_equivalence::parse_clean(&text, &mut buf, target.version, target.legacy) else {
        return true;
    };
    // A tree the runner would not inspect is not walked here either.
    if crate::ast::deeper_than(&parsed.node(), crate::runner::MAX_AST_DEPTH) {
        return true;
    }
    let raises = text.contains("rubocop") && !crate::directives::ignoring_disable_comments();
    seen.push(parent.clone());
    let clean = helpers::thread_safety::each_node(&parsed.node())
        .iter()
        .filter_map(|n| n.as_class_node())
        .all(|c| requires_plugin(&c) || required_by_parent(&c, &parent, target, seen) || raises);
    seen.pop();
    clean
}

impl Cop for CallRequiresPlugin {
    fn kinds(&self) -> &'static [usize] {
        &[kind::CLASS_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let class = node.as_class_node().unwrap();
        if requires_plugin(&class) {
            return;
        }
        let path = PathBuf::from(cx.src.absolute_path());
        let target = Target { version: cx.src.version, legacy: cx.src.legacy() };
        if !required_by_parent(&class, &path, target, &mut vec![path.clone()]) {
            let (s, e) = helpers::node_types::range(node);
            let msg = "Use `requires_plugin` in controllers to prevent routes from being accessible when plugin is disabled.";
            cx.add(s, e, msg);
        }
    }
}
