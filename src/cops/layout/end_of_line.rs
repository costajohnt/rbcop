use crate::prelude::*;

pub const NAME: &str = "Layout/EndOfLine";
pub static COP: EndOfLine = EndOfLine;
pub struct EndOfLine;

impl Cop for EndOfLine {
    fn on_file(&self, cx: &mut Cx) {
        let crlf = match cx.cfg.str("EnforcedStyle") {
            Some("crlf") => true,
            Some("lf") => false,
            // `native`
            _ => crate::config::native_crlf(),
        };
        let last_line = helpers::parser_tokens::last_token_line(cx.src).unwrap_or(cx.src.lines.len());
        for (index, line) in cx.src.raw_text.split_inclusive('\n').enumerate() {
            if index >= last_line {
                break;
            }
            let msg = if crlf {
                if line.ends_with("\r\n") || (index == last_line - 1 && !line.ends_with('\n')) {
                    continue;
                }
                "Carriage return character missing."
            } else {
                if !line.ends_with('\r') && !line.ends_with("\r\n") {
                    continue;
                }
                "Carriage return character detected."
            };
            // RuboCop: normalised line start plus the raw line's length (CRLF included).
            let start = cx.src.line_start(index + 1);
            let rest = &cx.src.text[start..];
            // The raw line (with its CR) is longer than the normalised one; on the last line the
            // range runs past the end of the text, as it does in RuboCop.
            let want = line.chars().count();
            let have = rest.chars().count();
            let end = rest.char_indices().nth(want).map_or(cx.src.text.len() + want.saturating_sub(have), |(i, _)| start + i);
            cx.add(start, end, msg);
            break;
        }
    }
}
