use crate::config::value::ruby_regex;
use crate::helpers::i18n::{
    RAILS_DECORATORS, SENTENCE, STRING_KINDS, Sentence, gem_regex, parent_method, posix_classes, raised, sentences,
};
use crate::prelude::*;

pub const NAME: &str = "I18n/RailsI18n/DecorateString";
pub static COP: DecorateString = DecorateString;
pub struct DecorateString;

static FRAGMENTED_SENTENCE: LazyLock<Regex> = LazyLock::new(|| {
    gem_regex(r"^\s*([[:upper:]][[:alpha:]]*[[:blank:]]+.*)|([[:alpha:]]*[[:blank:]]+.*[.!?])$")
});
static FRAGMENT: LazyLock<Regex> = LazyLock::new(|| gem_regex(r"^\s*[[:alpha:]]*[[:blank:]]+.*$"));

/// `regexp_from_config || regexp_from_string_type`
fn regexp(cx: &Cx) -> Sentence {
    let config = |literal: &str| ruby_regex(literal).map_or(Sentence::Invalid, Sentence::Config);
    match cx.cfg.get("Regexp") {
        None | Some(Value::Null | Value::Bool(false)) => {}
        Some(Value::Regex(r)) => return config(&posix_classes(r)),
        // `Regexp.new` of a String: slashes around it are part of the pattern, not a literal's.
        Some(Value::Str(s)) => return config(&format!("(?:){}", posix_classes(s))),
        Some(_) => return Sentence::Invalid,
    }
    let kind = cx.cfg.get("EnforcedSentenceType").and_then(Value::as_string).unwrap_or_default().to_lowercase();
    Sentence::Fixed(match kind.as_str() {
        "fragmented_sentence" => &FRAGMENTED_SENTENCE,
        "fragment" => &FRAGMENT,
        _ => &SENTENCE,
    })
}

impl Cop for DecorateString {
    fn kinds(&self) -> &'static [usize] {
        STRING_KINDS
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        for f in sentences(cx, node, &regexp(cx)) {
            if let Some(m) = parent_method(cx, node).filter(|_| !f.piece) {
                // parent_is_translator?
                if m.send {
                    match m.selector {
                        Some(s) if RAILS_DECORATORS.contains(&s.as_str()) && m.i18n_or_no_receiver => continue,
                        Some(_) => {}
                        // `foo.("...")`: `loc.selector` is nil
                        None => return crate::runner::cop_error_at(NAME, cx.src, crate::runner::visiting()),
                    }
                }
                // parent_is_indexer?
                if m.name == "[]" {
                    continue;
                }
            }
            if !f.piece && cx.cfg.bool("IgnoreExceptions") == Some(true) && raised(cx, node) {
                continue;
            }
            cx.add(f.start, f.end, "decorator is missing around sentence");
        }
    }
}
