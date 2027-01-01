use crate::prelude::*;
use ruby_prism::CallNode;

pub const NAME: &str = "RSpecRails/FileFixture";
pub static COP: FileFixture = FileFixture;
pub struct FileFixture;

const MSG: &str = "Prefer `file_fixture` for files under `spec/fixtures`.";
const FIXTURES_DIR: &str = "spec/fixtures";

/// `(send (const {nil? cbase} :Rails) :root)`
fn rails_root(node: &Node) -> bool {
    helpers::rspec::plain_send(node, "root").is_some_and(|c| {
        send_args(&c).is_empty() && c.receiver().is_some_and(|r| helpers::parser_parent::is_top_const(&r, "Rails"))
    })
}

fn path_method(call: &CallNode) -> bool {
    !is_csend(call) && matches!(method_name(call), "join" | "/" | "+")
}

/// `(send _ :file_fixture_path= ...)`
fn file_fixture_path_assignment(parent: Option<&Node>) -> bool {
    parent.and_then(|p| p.as_call_node()).is_some_and(|c| !is_csend(&c) && method_name(&c) == "file_fixture_path=")
}

/// The literal prefix of the path points inside `spec/fixtures`, or at `spec/fixtures` itself with
/// dynamic segments after it.
fn fixture_path(prefix: &str, dynamic: bool) -> bool {
    let prefix = prefix.trim_end_matches('/');
    prefix.strip_prefix(FIXTURES_DIR).is_some_and(|rest| rest.starts_with('/') || (rest.is_empty() && dynamic))
}

/// Joins the leading literal text of the arguments and reports whether a non-literal part follows.
fn literal_prefix(arguments: &[Node]) -> (String, bool) {
    let mut segments = Vec::new();
    for argument in arguments {
        let (text, dynamic) = literal_text(argument);
        segments.push(text);
        if dynamic {
            return (segments.join("/"), true);
        }
    }
    (segments.join("/"), false)
}

/// The leading literal text of one argument and whether a non-literal part follows it.
fn literal_text(node: &Node) -> (String, bool) {
    match node {
        Node::StringNode { .. } => (string_value(node), false),
        Node::InterpolatedStringNode { .. } => {
            literal_run(&node.as_interpolated_string_node().unwrap().parts().iter().collect::<Vec<_>>())
        }
        _ => concatenation_text(node).unwrap_or((String::new(), true)),
    }
}

/// `'spec/fixtures/' + name`, including longer `+` chains.
fn concatenation_text(node: &Node) -> Option<(String, bool)> {
    let call = helpers::rspec::plain_send(node, "+")?;
    let (left, dynamic) = literal_text(&call.receiver()?);
    if dynamic {
        return Some((left, true));
    }
    let (right, dynamic) = literal_text(send_args(&call).first()?);
    Some((left + &right, dynamic))
}

fn string_value(node: &Node) -> String {
    String::from_utf8_lossy(node.as_string_node().unwrap().unescaped()).into_owned()
}

/// The leading `str` children of a `dstr` and whether other children follow them.
fn literal_run(nodes: &[Node]) -> (String, bool) {
    // text between interpolations has no delimiter; an adjacent multi-line literal is a `dstr`
    let is_str = |n: &&Node| {
        n.as_string_node().is_some_and(|s| s.opening_loc().is_none()) || helpers::rspec::is_str(n)
    };
    let literal: Vec<&Node> = nodes.iter().take_while(is_str).collect();
    (literal.iter().map(|n| string_value(n)).collect(), literal.len() < nodes.len())
}

impl FileFixture {
    fn on_send(&self, cx: &mut Cx, call: &CallNode) {
        // {(send (send (const {nil? cbase} :Rails) :root) {:join :/ :+} $...)
        //  (send (const {nil? cbase} :File) :join (send (const {nil? cbase} :Rails) :root) $...)}
        let Some(receiver) = call.receiver().filter(|_| path_method(call)) else { return };
        let mut segments = send_args(call);
        if !rails_root(&receiver) {
            let file_join = method_name(call) == "join"
                && helpers::parser_parent::is_top_const(&receiver, "File")
                && segments.first().is_some_and(rails_root);
            if !file_join {
                return;
            }
            segments.remove(0);
        }
        // extend_path: the arguments of the `join`, `/` and `+` calls chained onto the node
        let mut ancestors = cx.ancestors;
        let mut start = helpers::rspec::block_of(call).is_none();
        while start
            && let Some(parent) = ancestors.last().and_then(|p| p.as_call_node())
            && path_method(&parent)
        {
            segments.extend(send_args(&parent));
            ancestors = &ancestors[..ancestors.len() - 1];
            start = helpers::rspec::block_of(&parent).is_none();
        }
        if start && file_fixture_path_assignment(helpers::parser_parent::parser_parent(ancestors)) {
            return;
        }
        let (prefix, dynamic) = literal_prefix(&segments);
        if fixture_path(&prefix, dynamic)
            && let Some(sel) = call.message_loc()
        {
            cx.add(sel.start_offset(), sel.end_offset(), MSG);
        }
    }
}

impl Cop for FileFixture {
    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE, kind::INTERPOLATED_STRING_NODE]
    }

    fn restrict_on_send(&self) -> &'static [&'static str] {
        &["join", "/", "+"]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        if let Some(call) = node.as_call_node() {
            return self.on_send(cx, &call);
        }
        // (dstr (begin (send (const {nil? cbase} :Rails) :root)) $...)
        let parts: Vec<Node> = node.as_interpolated_string_node().unwrap().parts().iter().collect();
        let Some((first, rest)) = parts.split_first() else { return };
        let root = first
            .as_embedded_statements_node()
            .and_then(|e| e.statements())
            .is_some_and(|s| s.body().len() == 1 && s.body().iter().all(|n| rails_root(&n)));
        if !root || file_fixture_path_assignment(helpers::parser_parent::parser_parent(cx.ancestors)) {
            return;
        }
        let (text, dynamic) = literal_run(rest);
        if fixture_path(text.trim_start_matches('/'), dynamic) {
            let (s, e) = helpers::rspec::node_range(node);
            cx.add(s, e, MSG);
        }
    }
}
