use crate::helpers::graphql::{field_name, field_node, field_statement, range_including_heredoc, schema_member_body};
use crate::helpers::range_help::{Side, Surrounding, range_with_surrounding_space};
use crate::helpers::heredoc::Span;
use crate::prelude::*;
use std::collections::HashMap;

/// Per class or module start: its body's `field` statements by name.
#[derive(Default)]
struct Fields(HashMap<usize, HashMap<String, Vec<(usize, Span)>>>);

pub const NAME: &str = "GraphQL/MultipleFieldDefinitions";
pub static COP: MultipleFieldDefinitions = MultipleFieldDefinitions;
pub struct MultipleFieldDefinitions;

impl Cop for MultipleFieldDefinitions {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE]
    }

    fn restrict_on_send(&self) -> &'static [&'static str] {
        &["field"]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let call = node.as_call_node().unwrap();
        let t = cx.src.target_ruby;
        let Some(name) = field_name(&call, t) else { return };
        let (range, name) = field_node(cx, &call, name);
        let anc = cx.ancestors;
        let Some(owner) = anc.iter().rev().find(|a| a.as_class_node().is_some() || a.as_module_node().is_some()) else {
            return;
        };
        // The body's fields by name, once per class or module: (body index, range) in body order.
        let fields = cx.state::<Fields>().0.entry(owner.location().start_offset()).or_insert_with(|| {
            let mut by_name: HashMap<String, Vec<(usize, Span)>> = HashMap::new();
            for (i, n) in schema_member_body(anc).iter().enumerate() {
                if let Some((n_name, _)) = field_statement(n, t) {
                    by_name.entry(n_name).or_default().push((i, helpers::node_types::range(n)));
                }
            }
            by_name
        });
        let defs = fields.get(&name).cloned().unwrap_or_default();
        let src = cx.src;
        // `node != multiple_definitions.last` compares the trees.
        let Some(&(_, last)) = defs.last() else { return };
        if defs.len() == 1 || !helpers::node_equality::same(src, range, last) {
            return;
        }
        if !defs.windows(2).any(|w| w[1].0 - w[0].0 > 1) {
            return;
        }
        let body = schema_member_body(anc);
        let defs: Vec<(usize, &Node)> = defs.iter().map(|&(i, _)| (i, &body[i])).collect();
        let mut edits: Vec<(Span, String, Span)> = Vec::new();
        for w in defs.windows(2) {
            if w[1].0 - w[0].0 <= 1 {
                continue;
            }
            let first = range_including_heredoc(src, w[0].1);
            let second = range_including_heredoc(src, w[1].1);
            let remove = range_with_surrounding_space(
                src.text,
                second.0,
                second.1,
                Surrounding { side: Side::Left, ..Default::default() },
            );
            edits.push((first, format!("\n{}", &src.text[second.0..second.1]), remove));
        }
        cx.add_fix(range.0, range.1, "Group multiple field definitions together.", |c| {
            for (first, text, remove) in &edits {
                c.insert_after(first.0, first.1, text);
                c.remove(remove.0, remove.1);
            }
        });
    }
}
