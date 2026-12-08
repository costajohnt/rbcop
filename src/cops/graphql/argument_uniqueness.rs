use crate::helpers::graphql::{argument_name, block_owners, class_full_name, is_nested_class, str_value, sym_value, walk};
use crate::prelude::*;
use std::collections::HashSet;

pub const NAME: &str = "GraphQL/ArgumentUniqueness";
pub static COP: ArgumentUniqueness = ArgumentUniqueness;
pub struct ArgumentUniqueness;

/// `describe_field_name` of the nearest `field` block around the argument.
fn field_description(ancestors: &[Node], src: &crate::source::Source) -> Option<String> {
    let target_ruby = src.target_ruby;
    let field = block_owners(ancestors).find(|c| method_name(c) == "field")?;
    let args = send_args(&field);
    Some(match args.first() {
        None => "without a name".into(),
        Some(n) if sym_value(n, target_ruby).is_some() => format!("`{}`", sym_value(n, target_ruby).unwrap()),
        Some(n) if str_value(n, src).is_some() => {
            format!("`{}`", String::from_utf8_lossy(&str_value(n, src).unwrap()))
        }
        Some(n) if n.as_local_variable_read_node().is_some() => {
            format!("with name from `{}` variable", node_text(n))
        }
        Some(n) => format!("with name from `{}` expression", node_text(n)),
    })
}

impl Cop for ArgumentUniqueness {
    fn kinds(&self) -> &'static [usize] {
        &[kind::CLASS_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        if is_nested_class(cx.ancestors) {
            return;
        }
        let src = cx.src;
        let t = src.target_ruby;
        let mut seen: HashSet<(String, Option<String>, String)> = HashSet::new();
        let mut offenses = Vec::new();
        walk(node, &mut |n, anc| {
            let Some(call) = n.as_call_node() else { return };
            let Some(name) = argument_name(&call, t) else { return };
            let field = field_description(anc, src);
            if !seen.insert((class_full_name(anc), field.clone(), name.clone())) {
                let in_field = field.map(|f| format!(" in field {f}")).unwrap_or_default();
                let msg = format!(
                    "Argument names should only be defined once per block. Argument `{name}` is duplicated{in_field}."
                );
                offenses.push((send_range(&call), msg));
            }
        });
        for ((s, e), msg) in offenses {
            cx.add(s, e, msg);
        }
    }
}
