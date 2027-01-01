use crate::helpers::alignment::cop_enabled;
use crate::helpers::comments_help::contains_comments;
use crate::prelude::*;

pub const NAME: &str = "Style/EmptyMethod";
pub static COP: EmptyMethod = EmptyMethod;
pub struct EmptyMethod;

impl Cop for EmptyMethod {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::DEF_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let def = node.as_def_node().unwrap();
        let (s, e) = (node.location().start_offset(), node.location().end_offset());
        let (first, last) = (cx.src.line_of(s), cx.src.line_of(e));
        if def.body().is_some() || contains_comments(cx, first, last + 1) {
            return;
        }
        let compact = cx.cfg.str("EnforcedStyle") != Some("expanded");
        // compact?: a receiver or an argument spanning several lines can't go on one line anyway.
        let multiline =
            |a: &Node| cx.src.line_of(a.location().start_offset()) != cx.src.line_of(a.location().end_offset());
        // parser drops the parens of `def (expr).foo`
        let receiver = def.receiver().map(|r| r.as_parentheses_node().and_then(|p| p.body()).unwrap_or(r));
        let multiline_part = receiver.as_ref().is_some_and(multiline)
            || def.parameters().map(|p| parameter_nodes(&p)).unwrap_or_default().iter().any(multiline);
        if (compact && (first == last || multiline_part)) || (!compact && first != last) {
            return;
        }
        if compact
            && cop_enabled(cx, "Style/SingleLineMethods")
            && cx.config.for_cop("Style/SingleLineMethods").bool("AllowIfMethodIsEmpty") == Some(false)
        {
            return;
        }
        let scope = receiver
            .map(|r| {
                let before = cx.src.slice(def.def_keyword_loc().end_offset(), r.location().start_offset());
                if before.contains('(') { format!("({}).", node_text(&r)) } else { format!("{}.", node_text(&r)) }
            })
            .unwrap_or_default();
        // heredoc_before_end?: a heredoc opened on the def's line or in its arguments.
        let line_start = cx.src.line_start(first);
        let heredoc = cx.src.root.as_ref().is_some_and(|r| {
            helpers::heredoc::heredoc_starts(r).into_iter().any(|h| (line_start..e).contains(&h))
        });
        let args: Vec<&str> = def.parameters().map(|p| parameter_nodes(&p)).unwrap_or_default().iter().map(node_text).collect();
        let arguments = if args.is_empty() {
            String::new()
        } else if def.lparen_loc().is_some() {
            format!("({})", args.join(", "))
        } else {
            format!(" {}", args.join(", "))
        };
        let name = std::str::from_utf8(def.name().as_slice()).unwrap_or("");
        let joint = if compact { "; ".to_string() } else { format!("\n{}", " ".repeat(cx.src.column(s))) };
        let correction = format!("def {scope}{name}{arguments}{joint}end");
        let max = cop_enabled(cx, "Layout/LineLength")
            .then(|| helpers::statement_modifier::line_length_max(&cx.config.for_cop("Layout/LineLength")));
        let exceeds = compact && max.is_some_and(|m| cx.src.char_len(&correction) as f64 > m);
        let msg = if compact {
            "Put empty method definitions on a single line."
        } else {
            "Put the `end` of empty method definitions on the next line."
        };
        cx.add_fix(s, e, msg, |c| {
            if !heredoc && !exceeds {
                c.replace(s, e, &correction);
            }
        });
    }
}
