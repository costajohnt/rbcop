use crate::prelude::*;

pub const NAME: &str = "Layout/IndentationStyle";
pub static COP: IndentationStyle = IndentationStyle;
pub struct IndentationStyle;

/// Ranges of delimited xstr literals and bodies of xstr heredocs (`facts.string_ranges` holds the
/// str and dstr ones).
#[derive(Default)]
struct Commands(Vec<(usize, usize)>);

impl Cop for IndentationStyle {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::X_STRING_NODE, kind::INTERPOLATED_X_STRING_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let src = cx.src;
        let range = match helpers::heredoc::body_range(node) {
            Some((body, end)) => (src.line_start(src.line_of(body)), end),
            None => helpers::node_types::range(node),
        };
        cx.state::<Commands>().0.push(range);
    }

    fn on_file(&self, cx: &mut Cx) {
        let tabs = cx.cfg.str("EnforcedStyle") == Some("tabs");
        let (bad, msg) = if tabs { (' ', "Space detected in indentation.") } else { ('\t', "Tab detected in indentation.") };
        // Alignment#configured_indentation_width
        let width = cx.cfg.int("IndentationWidth").or_else(|| cx.config.for_cop("Layout/IndentationWidth").int("Width"));
        let width = width.unwrap_or(2).max(0) as usize;
        let commands = std::mem::take(&mut cx.state::<Commands>().0);
        for (i, line) in cx.src.lines.iter().enumerate() {
            // /\A\s*\t+/ (spaces style) or /\A +/ (tabs style: spaces after the tabs are alignment)
            let ws = if tabs {
                line.len() - line.trim_start_matches(' ').len()
            } else {
                line.len() - line.trim_start_matches(helpers::ruby_string::is_space).len()
            };
            let Some(last) = line[..ws].rfind(bad) else { continue };
            let start = cx.src.line_start(i + 1);
            let end = start + last + 1;
            if cx.facts.string_ranges.iter().chain(&commands).any(|&(s, e)| s <= start && end <= e) {
                continue;
            }
            let ws = &line[..last + 1];
            cx.add_fix(start, end, msg, |c| {
                if ws.contains('\t') {
                    c.replace(start, end, &ws.replace('\t', &" ".repeat(width)));
                } else {
                    // gsub(/\A\s+/) { "\t" * (match.size / width) }: the range is all whitespace.
                    // A zero width raises ZeroDivisionError there (a cop error); so does `/` here.
                    c.replace(start, end, &"\t".repeat(ws.chars().count() / width));
                }
            });
        }
    }
}
