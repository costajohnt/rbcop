use crate::prelude::*;
use helpers::alignment::{configured_indentation_width, enabled_cop_str};
use helpers::alignment_corrector::{Settings, correct};
use helpers::multiline_element_indentation::{Words, check_right, claiming_paren, first_message, indent_base};

pub const NAME: &str = "Layout/FirstHashElementIndentation";
pub static COP: FirstHashElementIndentation = FirstHashElementIndentation;
pub struct FirstHashElementIndentation;

const WORDS: Words = Words {
    brace_style: "align_braces",
    what: "hash",
    bracket: "brace",
    opening: "opening brace",
    left_name: "left curly brace",
};

/// Parser key source length: a `key:` label's symbol excludes the colon (quoted labels included: the
/// pair then has no operator of its own, the colon sits in the key's closing).
fn key_length(pair: &ruby_prism::AssocNode) -> usize {
    let text = node_text(&pair.key());
    let text = if pair.operator_loc().is_none() { text.strip_suffix(':').unwrap_or(text) } else { text };
    text.chars().count()
}

/// `HashAlignmentStyles::SeparatorAlignment#checkable_layout?`: every pair starts a line of its own
/// with its value on the key's line, all with one kind of separator.
// ponytail: the same check as `Ctx::checkable` in hash_alignment.rs, which works on that cop's own
// elements; share it when either changes.
fn checkable_layout(src: &crate::source::Source, elements: &[Node], pairs: &[ruby_prism::AssocNode]) -> bool {
    let lines = |n: &Node| (src.line_of(n.location().start_offset()), src.line_of(n.location().end_offset()));
    let rocket = |p: &ruby_prism::AssocNode| p.operator_loc().is_some_and(|o| o.as_slice() == b"=>");
    let on_same_line = pairs.windows(2).any(|w| {
        let (a, b) = (lines(&w[0].as_node()), lines(&w[1].as_node()));
        a.1 == b.0 || a.0 == b.1
    });
    // pair_after_kwsplat_on_same_line?
    let after_same_line =
        elements.windows(2).any(|w| w[1].as_assoc_node().is_some() && lines(&w[0]).1 == lines(&w[1]).0);
    !on_same_line
        && !after_same_line
        && pairs.iter().all(|p| rocket(p) == rocket(&pairs[0]) && lines(&p.key()).1 == lines(&p.value()).0)
        && pairs[0].value().as_implicit_node().is_none()
}

impl Cop for FirstHashElementIndentation {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::HASH_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let hash = node.as_hash_node().unwrap();
        let (open, close) = (hash.opening_loc(), hash.closing_loc());
        let src = cx.src;
        let left = open.start_offset();
        let fixed_args = enabled_cop_str(cx, "Layout/ArgumentAlignment", "EnforcedStyle").as_deref()
            == Some("with_fixed_indentation");
        let paren = if fixed_args { None } else { claiming_paren(src, node, cx.ancestors, left) };
        let n = cx.ancestors.len();
        let parent = n.checked_sub(1).map(|i| &cx.ancestors[i]);
        let grandparent = n.checked_sub(2).map(|i| &cx.ancestors[i]);
        let elements: Vec<Node> = hash.elements().iter().collect();
        let pairs: Vec<_> = elements.iter().filter_map(|e| e.as_assoc_node()).collect();
        let base = |cx: &Cx| indent_base(cx, WORDS.brace_style, left, !pairs.is_empty(), paren, parent, grandparent);

        if pairs.first().is_some_and(|p| src.line_of(p.location().start_offset()) == src.line_of(left)) {
            return;
        }
        // check_first_pair: a first pair that does not begin its line is left alone.
        if let Some(first) = pairs.first().filter(|p| src.begins_its_line(p.location().start_offset())) {
            let (start, end) = (first.location().start_offset(), first.location().end_offset());
            let rocket = first.operator_loc().is_some_and(|o| o.as_slice() == b"=>");
            let key = if rocket { "EnforcedHashRocketStyle" } else { "EnforcedColonStyle" };
            let separator = cx.config.for_cop("Layout/HashAlignment").str(key) == Some("separator")
                && checkable_layout(src, &elements, &pairs);
            // Only single-line keys count, and a multiline first key gets no offset.
            let single_line = |p: &ruby_prism::AssocNode| {
                let k = p.key().location();
                src.line_of(k.start_offset()) == src.line_of(k.end_offset())
            };
            let offset = if separator && single_line(first) {
                let max = pairs.iter().filter(|p| single_line(p)).map(key_length).max().unwrap();
                (max - key_length(first)) as i64
            } else {
                0
            };
            let (b, t) = base(cx);
            let delta = b + configured_indentation_width(cx) + offset - src.column(start) as i64;
            helpers::multiline_element_indentation::detect(cx, WORDS.brace_style, (start, end), offset, left, paren, delta);
            if delta != 0 {
                let key_line = src.line_of(first.key().location().start_offset());
                let pair = first.as_node();
                let (range, node) = if src.line_of(first.value().location().start_offset()) <= key_line {
                    ((start, end), Some(&pair))
                } else {
                    let ls = src.line_start(key_line);
                    ((ls, ls + src.lines.get(key_line - 1).map_or(0, |l| l.len())), None)
                };
                let set = Settings::of(cx);
                cx.add_fix(start, end, first_message(cx, &WORDS, &t), |c| {
                    correct(c, src, set, range.0, range.1, node, delta, false)
                });
            }
        }
        check_right(cx, &WORDS, (close.start_offset(), close.end_offset()), base(cx));
    }
}
