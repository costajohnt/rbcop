use crate::helpers::discourse as d;
use crate::prelude::*;

pub const NAME: &str = "Discourse/Services/GroupKeywords";
pub static COP: GroupKeywords = GroupKeywords;
pub struct GroupKeywords;

const KEYWORDS: &[&str] = &["step", "model", "policy"];

/// top_level?: every parser ancestor is a `begin`, `class` or `block`.
fn is_top_level(cx: &Cx, call: &ruby_prism::CallNode) -> bool {
    use crate::helpers::thread_safety::Anc;
    helpers::rspec::block_of(call).is_none_or(|b| helpers::rspec::is_plain(&b))
        && helpers::thread_safety::parser_ancestors(cx.ancestors).iter().all(|a| match a {
            Anc::Block { plain, .. } => *plain,
            Anc::Node(n) => matches!(n, Node::ClassNode { .. } | Node::StatementsNode { .. } | Node::ParenthesesNode { .. }),
        })
}

impl Cop for GroupKeywords {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::CLASS_NODE, kind::CALL_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        // @service stays set for the rest of the file once a service class is seen.
        if let Some(class) = node.as_class_node() {
            if d::includes_service_base(&class) {
                *cx.state::<bool>() = true;
            }
            return;
        }
        let call = node.as_call_node().unwrap();
        if is_csend(&call) || !KEYWORDS.contains(&method_name(&call)) || !*cx.state::<bool>() || !is_top_level(cx, &call) {
            return;
        }
        // The right sibling of a send with a block is the block's `args`.
        if helpers::rspec::block_of(&call).is_some() {
            return;
        }
        let (s, e) = send_range(&call);
        if !d::blank_after(cx, cx.src.line_of(s)) {
            return;
        }
        let Some((siblings, i)) = d::begin_siblings(cx.ancestors, node) else { return };
        let Some(next) = siblings.get(i + 1) else { return };
        let keyword = helpers::rspec::send_call(next).is_some_and(|c| !is_csend(&c) && KEYWORDS.contains(&method_name(&c)));
        if !keyword && !d::is_single_line_block(cx, next) {
            return;
        }
        static BLANK_LINES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^\n+").unwrap());
        let next_start = next.location().start_offset();
        let content = BLANK_LINES.replace_all(cx.src.slice(e, next_start), "\n").into_owned();
        cx.add_fix(s, e, "Group one-liner steps together by removing extra empty lines.", |c| {
            c.replace(e, next_start, &content)
        });
    }
}
