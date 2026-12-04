use crate::helpers::graphql::{
    body_children, field_name, field_node, field_statement, find_method_definition, is_sorbet_signature, kwarg,
    FirstComments, range_including_heredoc, resolver_method_name, schema_member_body, source_range_with_comment,
};
use crate::helpers::range_help::{Side, Surrounding, range_with_surrounding_space};
use crate::prelude::*;
use crate::source::Source;

pub const NAME: &str = "GraphQL/FieldDefinitions";
pub static COP: FieldDefinitions = FieldDefinitions;
pub struct FieldDefinitions;

fn left() -> Surrounding {
    Surrounding { side: Side::Left, ..Default::default() }
}

/// Ruby's `String#strip`.
fn strip(s: &str) -> &str {
    s.trim_matches(|c: char| c.is_ascii_whitespace() || c == '\0')
}

/// `" " * node.location.column`
fn indent(src: &Source, node: &Node) -> String {
    " ".repeat(src.column(node.location().start_offset()))
}

/// source_range_with_comment_and_heredoc
fn range_with_comment_and_heredoc(src: &Source, comments: &FirstComments, node: &Node) -> (usize, usize) {
    let (s, e) = source_range_with_comment(src, comments, node);
    (s, e.max(range_including_heredoc(src, node).1))
}

/// insert_new_resolver + remove_old_resolver: move `moved` (body[idx]) after `after`, with the
/// Sorbet signature before it.
fn move_after(src: &Source, comments: &FirstComments, body: &[Node], idx: usize, after: &Node) -> Vec<(usize, usize, String)> {
    let moved = &body[idx];
    let sig = idx.checked_sub(1).map(|i| &body[i]).filter(|n| is_sorbet_signature(n));
    let range = range_with_comment_and_heredoc(src, comments, moved);
    let signature = sig.map_or(String::new(), |s| {
        let (a, b) = source_range_with_comment(src, comments, s);
        format!("\n{}{}", indent(src, s), strip(&src.text[a..b]))
    });
    let text = format!("\n{signature}\n{}{}\n", indent(src, moved), strip(&src.text[range.0..range.1]));
    let target = range_including_heredoc(src, after);
    let mut edits = vec![(target.0, target.1, text)];
    let (rs, re) = range_with_surrounding_space(src.text, range.0, range.1, left());
    edits.push((rs, re, String::new()));
    if let Some(s) = sig {
        let (a, b) = source_range_with_comment(src, comments, s);
        let (rs, re) = range_with_surrounding_space(src.text, a, b, left());
        edits.push((rs, re, String::new()));
    }
    edits
}

fn apply(c: &mut Corrector, edits: &[(usize, usize, String)]) {
    for (i, (s, e, text)) in edits.iter().enumerate() {
        if i == 0 {
            c.insert_after(*s, *e, text);
        } else {
            c.remove(*s, *e);
        }
    }
}

/// references_constant_defined_in_between?: `node` names a constant that a class, module or
/// constant assignment between the first field and it defines.
fn references_constant_in_between(body: &[Node], first: usize, idx: usize) -> bool {
    let defined: Vec<Vec<u8>> = body[first + 1..idx]
        .iter()
        .filter_map(|n| match n {
            Node::ClassNode { .. } | Node::ModuleNode { .. } => {
                let path = n.as_class_node().map(|c| c.constant_path()).or_else(|| n.as_module_node().map(|m| m.constant_path()))?;
                short_name(&path)
            }
            Node::ConstantWriteNode { .. } => Some(n.as_constant_write_node()?.name().as_slice().to_vec()),
            Node::ConstantPathWriteNode { .. } => short_name(&n.as_constant_path_write_node()?.target().as_node()),
            _ => None,
        })
        .collect();
    helpers::thread_safety::each_node(&body[idx]).iter().filter_map(short_name).any(|n| defined.contains(&n))
}

fn short_name(n: &Node) -> Option<Vec<u8>> {
    match (n.as_constant_read_node(), n.as_constant_path_node()) {
        (Some(c), _) => Some(c.name().as_slice().to_vec()),
        (_, Some(p)) => Some(p.name()?.as_slice().to_vec()),
        _ => None,
    }
}

impl Cop for FieldDefinitions {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::CLASS_NODE, kind::MODULE_NODE, kind::CALL_NODE]
    }

    fn restrict_on_send(&self) -> &'static [&'static str] {
        &["field"]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let t = cx.src.target_ruby;
        let src = cx.src;
        let anc = cx.ancestors;
        let program = &anc[0];
        let style = cx.cfg.str("EnforcedStyle").unwrap_or_default().to_string();
        if let Some(call) = node.as_call_node() {
            if style != "define_resolver_after_definition" {
                return;
            }
            let Some(name) = field_name(&call, t) else { return };
            return resolver_after_definition(cx, &call, name);
        }
        if style != "group_definitions" {
            return;
        }
        let body = body_children(node.as_class_node().map_or_else(|| node.as_module_node().unwrap().body(), |c| c.body()));
        let fields: Vec<usize> = (0..body.len()).filter(|&i| field_statement(&body[i], t).is_some()).collect();
        let Some(&first) = fields.first() else { return };
        let mut comments: Option<FirstComments> = None;
        for (k, &idx) in fields.iter().enumerate() {
            if idx == first + k {
                continue;
            }
            let (s, e) = helpers::node_types::range(&body[idx]);
            if references_constant_in_between(&body, first, idx) {
                cx.add_with(s, e, "Group all field definitions together.", false);
                continue;
            }
            let comments = comments.get_or_insert_with(|| FirstComments::new(src, program));
            let edits = move_after(src, comments, &body, idx, &body[first]);
            cx.add_fix(s, e, "Group all field definitions together.", |c| apply(c, &edits));
        }
    }
}

/// define_resolver_after_definition: the field's resolver method must follow it.
fn resolver_after_definition(cx: &mut Cx, call: &ruby_prism::CallNode, name: String) {
    let t = cx.src.target_ruby;
    let src = cx.src;
    let anc = cx.ancestors;
    let program = &anc[0];
    let ((s, e), name) = field_node(cx, call, name);
    // A field with a block is the block, whose Kwargs are empty (the pattern matches a send).
    let is_send = (s, e) == send_range(call);
    let body = schema_member_body(anc);
    let defs: Vec<usize> =
        (0..body.len()).filter(|&i| field_statement(&body[i], t).is_some_and(|(n, _)| n == name)).collect();
    let Some(&last) = defs.last() else { return };
    if !helpers::node_equality::same(src, (s, e), helpers::node_types::range(&body[last])) {
        return;
    }
    if is_send && ["resolver", "method", "hash_key"].iter().any(|k| kwarg(call, k, t).is_some()) {
        return;
    }
    let resolver = if is_send { resolver_method_name(call, &name, t) } else { name.clone() };
    let Some(def) = find_method_definition(&body, &resolver) else { return };
    let def_idx = body.iter().position(|n| std::ptr::eq(n, def)).unwrap();
    // fields_with_same_resolver
    let mut same: Vec<String> = Vec::new();
    for n in &body {
        let Some((fname, fcall)) = field_statement(n, t) else { continue };
        if fname == resolver {
            same = vec![fname];
            break;
        }
        let plain = fcall.block().is_none_or(|b| b.as_block_node().is_none());
        let rm = if plain { crate::helpers::graphql::resolver_method_option(&fcall, t) } else { None };
        if rm.as_deref() == Some(resolver.as_str()) {
            same.push(fname);
        }
    }
    // shortcut: an empty list raises in Ruby (`nil.name`); no offense here either.
    if same.last() != Some(&name) {
        return;
    }
    // shortcut: a field that is not a statement of the class body has no sibling index here.
    let Some(field_idx) = body.iter().position(|n| helpers::node_types::range(n) == (s, e)) else { return };
    match def_idx as isize - field_idx as isize {
        1 => return,
        2 if is_sorbet_signature(&body[def_idx - 1]) => return,
        _ => {}
    }
    let msg = if same.len() == 1 && defs.len() == 1 {
        "Define resolver method after field definition."
    } else {
        "Define resolver method after last field definition sharing resolver method."
    };
    let edits = move_after(src, &FirstComments::new(src, program), &body, def_idx, &body[field_idx]);
    cx.add_fix(s, e, msg, |c| apply(c, &edits));
}
