use crate::helpers::did_you_mean::ruby_sort_by_float;
use crate::helpers::graphql::{body_children, field_statement};
use crate::prelude::*;

pub const NAME: &str = "GraphQL/ExtractType";
pub static COP: ExtractType = ExtractType;
pub struct ExtractType;

/// Field#underscore_name
fn underscore_name(name: &str) -> String {
    static A: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([A-Z0-9]+)([A-Z][a-z])").unwrap());
    static B: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([a-z0-9])([A-Z])").unwrap());
    let w = A.replace_all(name, "${1}_${2}");
    let w = B.replace_all(&w, "${1}_${2}");
    w.replace('-', "_").to_lowercase()
}

impl Cop for ExtractType {
    fn kinds(&self) -> &'static [usize] {
        &[kind::CLASS_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let class = node.as_class_node().unwrap();
        let t = cx.src.target_ruby;
        let ignored = cx.cfg.strings("Prefixes");
        let max = cx.cfg.int("MaxFields").unwrap_or(0);
        // (name, range) per field statement
        let fields: Vec<(String, (usize, usize))> = body_children(class.body())
            .iter()
            .filter_map(|n| field_statement(n, t).map(|(name, _)| (name, helpers::node_types::range(n))))
            .collect();
        // `fractured`: prefix => field indices, in insertion order
        let mut fractured: Vec<(String, Vec<usize>)> = Vec::new();
        for (i, (name, _)) in fields.iter().enumerate() {
            let underscored = underscore_name(name);
            if !underscored.contains('_') {
                continue;
            }
            // `*prefixes, _ = name.split("_")` (trailing empty fields dropped)
            let mut parts: Vec<&str> = underscored.split('_').collect();
            while parts.last() == Some(&"") {
                parts.pop();
            }
            parts.pop();
            let mut prev: Vec<String> = Vec::new();
            for part in parts {
                let prefix = prev.iter().map(String::as_str).chain([part]).collect::<Vec<_>>().join("_");
                if ignored.contains(&prefix) {
                    break;
                }
                match fractured.iter_mut().find(|(p, _)| *p == prefix) {
                    Some((_, v)) => v.push(i),
                    None => fractured.push((prefix.clone(), vec![i])),
                }
                prev.push(prefix);
            }
        }
        let mut keyed: Vec<(f64, usize)> =
            fractured.iter().enumerate().map(|(i, (p, _))| (p.chars().count() as f64, i)).collect();
        ruby_sort_by_float(&mut keyed);
        let mut offended: Vec<usize> = Vec::new();
        for &(_, k) in keyed.iter().rev() {
            let (prefix, members) = &fractured[k];
            let members: Vec<usize> = members.iter().copied().filter(|m| !offended.contains(m)).collect();
            if (members.len() as i64) < max {
                continue;
            }
            // With MaxFields <= 0 an emptied group reaches `fields.last.node` (nil): the cop raises
            // and the class's remaining groups are never checked.
            if members.is_empty() {
                return crate::runner::cop_error_at(NAME, cx.src, crate::runner::visiting());
            }
            let names: Vec<&str> = members.iter().map(|&m| fields[m].0.as_str()).collect();
            let (s, e) = fields[*members.last().unwrap()].1;
            let msg = format!(
                "Consider moving {} to a new type and adding the `{prefix}` field instead",
                names.join(", ")
            );
            cx.add(s, e, msg);
            offended.extend(members);
        }
    }
}
