use crate::helpers::i18n::{GETTEXT_DECORATORS, SENTENCE, STRING_KINDS, Sentence, parent_method, sentences};
use crate::prelude::*;

pub const NAME: &str = "I18n/GetText/DecorateString";
pub static COP: DecorateString = DecorateString;
pub struct DecorateString;

impl Cop for DecorateString {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        STRING_KINDS
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        for f in sentences(cx, node, &Sentence::Fixed(&SENTENCE)) {
            if let Some(m) = parent_method(cx, node).filter(|_| !f.piece) {
                if m.send {
                    match m.selector {
                        Some(s) if GETTEXT_DECORATORS.contains(&s.as_str()) => continue,
                        Some(_) => {}
                        // `foo.("...")`: `loc.selector` is nil
                        None => return crate::runner::cop_error_at(NAME, cx.src, crate::runner::visiting()),
                    }
                } else if m.name == "[]" {
                    continue;
                }
            }
            cx.add_fix(f.start, f.end, "decorator is missing around sentence", |c| {
                if f.is_str {
                    c.wrap(f.start, f.end, "_(", ")");
                }
            });
        }
    }
}
