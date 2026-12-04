use crate::helpers::graphql::{field_name, field_node, field_statement, range_including_heredoc, schema_member_body};
use crate::helpers::range_help::{Side, Surrounding, range_with_surrounding_space};
use crate::helpers::heredoc::Span;
use crate::prelude::*;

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
        let body = schema_member_body(cx.ancestors);
        // (body index, node) of each body field with this name
        let defs: Vec<(usize, &Node)> = body
            .iter()
            .enumerate()
            .filter(|(_, n)| field_statement(n, t).is_some_and(|(n, _)| n == name))
            .collect();
        let src = cx.src;
        // `node != multiple_definitions.last` compares the trees.
        let Some(&(_, last)) = defs.last() else { return };
        if defs.len() == 1 || !helpers::node_equality::same(src, range, helpers::node_types::range(last)) {
            return;
        }
        if !defs.windows(2).any(|w| w[1].0 - w[0].0 > 1) {
            return;
        }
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
