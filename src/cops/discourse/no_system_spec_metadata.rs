use crate::helpers::discourse as d;
use crate::prelude::*;

pub const NAME: &str = "Discourse/NoSystemSpecMetadata";
pub static COP: NoSystemSpecMetadata = NoSystemSpecMetadata;
pub struct NoSystemSpecMetadata;

/// corrected_hash_source: the hash without the offending pairs, on one line or a pair per line as
/// the hash was.
fn hash_source(cx: &Cx, hash: &Node, remaining: &[(usize, usize)]) -> String {
    let src = cx.src;
    let (hs, he) = helpers::node_types::range(hash);
    let multiline = src.line_of(hs) != src.line_of(he);
    let indent = |at: usize| " ".repeat(src.column(at));
    let mut body = String::new();
    for (i, &(s, e)) in remaining.iter().enumerate() {
        if i > 0 && multiline {
            body.push_str(",\n");
            body.push_str(&indent(s));
        } else if i > 0 {
            body.push_str(", ");
        }
        body.push_str(src.slice(s, e));
    }
    match hash.as_hash_node() {
        None => body,
        Some(_) if !multiline => format!("{{ {body} }}"),
        Some(h) => {
            format!("{{\n{}{body}\n{}}}", indent(remaining[0].0), indent(h.closing_loc().start_offset()))
        }
    }
}

impl Cop for NoSystemSpecMetadata {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        d::SEND_KINDS
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let Some(send) = d::on_send(cx, node) else { return };
        if !(send.is(&["describe"]) && (send.bare() || send.on_const("RSpec"))) {
            return;
        }
        let Some(hash) = send.args.last().filter(|a| helpers::node_types::is_hash(a)) else { return };
        let (offending, remaining): (Vec<_>, Vec<_>) = d::pairs(hash).into_iter().partition(|p| {
            d::is_sym_pair(cx, p, "type", "system") || (d::is_sym(cx, &p.key(), "system") && p.value().as_true_node().is_some())
        });
        let Some(first) = offending.first() else { return };
        let span = |p: &ruby_prism::AssocNode| (p.location().start_offset(), p.location().end_offset());
        let (s, e) = span(first);
        let (hs, he) = helpers::node_types::range(hash);
        let before = cx.src.slice(send.range.0, hs);
        let after = cx.src.slice(he, send.range.1);
        let new = if remaining.is_empty() {
            // `before_hash.sub(/,\s*\z/m, "")`
            let trimmed = before.trim_end_matches([' ', '\t', '\r', '\n', '\x0b', '\x0c']);
            format!("{}{after}", trimmed.strip_suffix(',').unwrap_or(before))
        } else {
            let remaining: Vec<(usize, usize)> = remaining.iter().map(span).collect();
            format!("{before}{}{after}", hash_source(cx, hash, &remaining))
        };
        cx.add_fix(s, e, "Remove redundant `type: :system` and `system: true` metadata from `RSpec.describe`.", |c| {
            c.replace(send.range.0, send.range.1, &new)
        });
    }
}
