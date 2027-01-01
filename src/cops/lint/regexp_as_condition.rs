use crate::prelude::*;

pub const NAME: &str = "Lint/RegexpAsCondition";
pub static COP: RegexpAsCondition = RegexpAsCondition;
pub struct RegexpAsCondition;

impl Cop for RegexpAsCondition {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::MATCH_LAST_LINE_NODE, kind::INTERPOLATED_MATCH_LAST_LINE_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        // `if (/a/ rescue b)` and a pattern's guard: the parser gem has a plain regexp there.
        let anc = cx.ancestors;
        let direct = anc.iter().rposition(|a| {
            !matches!(kind::of(a), kind::PARENTHESES_NODE | kind::STATEMENTS_NODE | kind::AND_NODE | kind::OR_NODE)
        });
        if direct.is_some_and(|i| match kind::of(&anc[i]) {
            kind::RESCUE_MODIFIER_NODE => true,
            kind::IF_NODE | kind::UNLESS_NODE => is_pattern_guard(&anc[i], &anc[..i]),
            _ => false,
        }) {
            return;
        }
        // Node#conditional?: not `begin ... end while` (while_post).
        let conditional = anc.iter().any(|a| match kind::of(a) {
            kind::IF_NODE | kind::UNLESS_NODE => true,
            kind::WHILE_NODE => !a.as_while_node().unwrap().is_begin_modifier(),
            kind::UNTIL_NODE => !a.as_until_node().unwrap().is_begin_modifier(),
            kind::CASE_NODE | kind::CASE_MATCH_NODE => true,
            _ => false,
        });
        if !conditional {
            return;
        }
        // ponytail: part_of_ignored_node? only matters for a match_current_line nested in another's
        // interpolation; not tracked.
        let loc = node.location();
        let (s, e) = (loc.start_offset(), loc.end_offset());
        let src = node_text(node);
        let not_parent = cx
            .parent()
            .and_then(|p| p.as_call_node())
            .filter(|c| method_name(c) == "!")
            .map(|c| {
                let l = c.location();
                (l.start_offset(), l.end_offset())
            });
        let msg = "Do not use regexp literal as a condition. The regexp literal matches `$_` implicitly.";
        cx.add_fix(s, e, msg, |c| match not_parent {
            Some((ps, pe)) => c.replace(ps, pe, &format!("!({src} =~ $_)")),
            None => c.replace(s, e, &format!("{src} =~ $_")),
        });
    }
}
