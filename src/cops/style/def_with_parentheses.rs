use crate::prelude::*;

pub const NAME: &str = "Style/DefWithParentheses";
pub static COP: DefWithParentheses = DefWithParentheses;
pub struct DefWithParentheses;

impl Cop for DefWithParentheses {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::DEF_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let def = node.as_def_node().unwrap();
        let (Some(l), Some(r), None) = (def.lparen_loc(), def.rparen_loc(), def.parameters()) else { return };
        let (start, end) = (l.start_offset(), r.end_offset());
        // parentheses_required?
        let after = cx.src.text.as_bytes().get(end).copied();
        if after != Some(b';') {
            let loc = node.location();
            let required = match def.equal_loc() {
                None => cx.src.line_of(loc.start_offset()) == cx.src.line_of(loc.end_offset()),
                // spaces_before_assignment?: `/\A(?:[ \t]|\\\n)+\z/`
                Some(eq) => {
                    let gap = cx.src.slice(end, eq.start_offset()).replace("\\\n", " ");
                    gap.is_empty() || !gap.bytes().all(|c| matches!(c, b' ' | b'\t'))
                }
            };
            if required {
                return;
            }
        }
        cx.add_fix(start, end, "Omit the parentheses in defs when the method doesn't accept any arguments.", |c| {
            c.remove(start, end)
        });
    }
}
