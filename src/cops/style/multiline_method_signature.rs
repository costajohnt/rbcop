use crate::helpers::range_help::{Side, Surrounding, range_with_surrounding_space};
use crate::helpers::statement_modifier::max_line_length;
use crate::helpers::whole_lines::range_by_whole_lines;
use crate::prelude::*;

pub const NAME: &str = "Style/MultilineMethodSignature";
pub static COP: MultilineMethodSignature = MultilineMethodSignature;
pub struct MultilineMethodSignature;

// Ruby `\s` and `String#strip` (strip also drops NUL)
fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\x0b' | '\x0c' | '\r')
}

impl Cop for MultilineMethodSignature {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::DEF_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let def = node.as_def_node().unwrap();
        let Some(params) = def.parameters() else { return };
        let args = parameter_nodes(&params);
        if args.is_empty() {
            return;
        }
        let src = cx.src;
        let start = node.location().start_offset();
        // arguments.last_line: the `)` line, or the last argument's
        let args_end = def.rparen_loc().map_or(params.location().end_offset(), |r| r.end_offset());
        let (opening_line, closing_line) = (src.line_of(start), src.line_of(args_end));
        if opening_line == closing_line {
            return;
        }
        // 1.92: a multiline argument (e.g. a default value) cannot be joined onto one line.
        if args.iter().any(|a| src.line_of(a.location().start_offset()) != src.line_of(a.location().end_offset())) {
            return;
        }
        if let Some(max) = max_line_length(cx) {
            // 1.92: the def's own column, not the line's indentation.
            let indentation = src.column(start);
            let mut width = 0;
            let mut in_space = false;
            for c in src.slice(start, args_end).chars() {
                if !(in_space && is_space(c)) {
                    width += 1;
                }
                in_space = is_space(c);
            }
            if (indentation + width) as f64 > max {
                return;
            }
        }
        let Some(lparen) = def.lparen_loc() else { return };
        let Some(rparen) = def.rparen_loc() else { return };
        let joined = args.iter().map(node_text).collect::<Vec<_>>().join(", ");
        let last_line = src.lines.get(closing_line - 1).copied().unwrap_or("");
        let last_line = last_line.trim_matches(|c| is_space(c) || c == '\0');
        let (first, last) = (args[0].location().start_offset(), args[args.len() - 1].location().end_offset());
        // remove_line_break_before_closing_parenthesis: what stood between the last argument and
        // the `)` line (a comment) moves to the end of that line.
        let close = last_line.starts_with(')').then(|| {
            let (ls, le) = range_by_whole_lines(src.text, rparen.start_offset(), rparen.end_offset(), false);
            let between = src.slice(last, ls);
            (le, between.strip_suffix('\n').unwrap_or(between))
        });
        let range = range_with_surrounding_space(src.text, first, last, Surrounding { side: Side::Left, ..Default::default() });
        let keyword_end = def.def_keyword_loc().end_offset();
        let prefix = (src.line_of(range.0) != opening_line).then(|| {
            let p = src.slice(keyword_end, lparen.start_offset()).trim_matches(|c| is_space(c) || c == '\0');
            format!(" {p}")
        });
        let (lp0, lp1) = (lparen.start_offset(), lparen.end_offset());
        cx.add_fix(start, node.location().end_offset(), "Avoid multi-line method signatures.", |c| {
            if let Some((line_end, between)) = close {
                c.remove(last, rparen.start_offset());
                c.insert_after(line_end, line_end, between);
            }
            if let Some(p) = &prefix {
                c.replace(keyword_end, lp0, p);
            }
            c.remove(range.0, range.1);
            c.insert_after(lp0, lp1, &joined);
        });
    }
}
