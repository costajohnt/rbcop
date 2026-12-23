use crate::prelude::*;

pub const NAME: &str = "Lint/RequireRelativeSelfPath";
pub static COP: RequireRelativeSelfPath = RequireRelativeSelfPath;
pub struct RequireRelativeSelfPath;

impl Cop for RequireRelativeSelfPath {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE]
    }

    fn restrict_on_send(&self) -> &'static [&'static str] {
        &["require_relative"]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let call = node.as_call_node().unwrap();
        if method_name(&call) != "require_relative" || is_csend(&call) {
            return;
        }
        let Some(first) = send_args(&call).into_iter().next() else { return };
        // ponytail: only `str` values; a dstr's `value` is not compared.
        let Some(s) = first.as_string_node() else { return };
        let value = s.unescaped();
        let Some(base) = std::path::Path::new(cx.src.path).file_name().and_then(|f| f.to_str()) else { return };
        // File.extname(path) == '.rb' (a bare `.rb` has no extension).
        let Some(stem) = base.strip_suffix(".rb").filter(|s| !s.is_empty()) else { return };
        if value != stem.as_bytes() && value != base.as_bytes() {
            return;
        }
        let (start, end) = send_range(&call);
        let has_block = call.block().is_some_and(|b| b.as_block_node().is_some());
        let range = removal_range(cx, (start, end), has_block);
        cx.add_fix(start, end, "Remove the `require_relative` that requires itself.", |c| {
            if let Some((rs, re)) = range {
                c.remove(rs, re);
            }
        });
    }
}

/// `removal_range`: None when the parent would not stay valid without the node.
fn removal_range(cx: &Cx, (start, end): (usize, usize), has_block: bool) -> Option<(usize, usize)> {
    use helpers::statement_position::{Owner, owner};
    let range = helpers::range_help::range_for_statement_removal(cx.src, start, end);
    let owner = owner(cx.ancestors).filter(|_| !has_block)?;
    let sequence = matches!(owner, Owner::Begin { .. } | Owner::Kwbegin);
    if owner == Owner::Root || (sequence && !helpers::value_used::value_used(cx.ancestors, start)) {
        return Some(range);
    }
    let whole = range == helpers::whole_lines::range_by_whole_lines(cx.src.text, start, end, true);
    let statement = match owner {
        Owner::Begin { delimited } => !delimited,
        Owner::Resbody(at) => cx.src.begins_its_line(at),
        Owner::Ternary | Owner::EndlessDef | Owner::Other => false,
        _ => true,
    };
    (whole && statement).then_some(range)
}
