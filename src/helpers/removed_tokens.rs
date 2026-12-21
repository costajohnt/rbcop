//! Comments and heredocs that a correction would drop with the source it removes.

use crate::helpers::parser_tokens::{translated_sorted, within};
use crate::source::Source;

/// `!range.single_line? && processed_source.tokens_within(range).any? { |token|
/// (token.comment? || token.type == :tSTRING_END) && range.contains?(token.pos) }`: `start..end`
/// holds a comment, or the end of a heredoc.
pub fn comment_or_heredoc(src: &Source, (start, end): (usize, usize)) -> bool {
    use crate::token_kind::{PM_TOKEN_COMMENT, PM_TOKEN_STRING_END};
    src.line_of(start) != src.line_of(end)
        && within(&translated_sorted(src), start, end).iter().any(|t| {
            matches!(t.kind, PM_TOKEN_COMMENT | PM_TOKEN_STRING_END) && start <= t.start && t.end <= end
        })
}
