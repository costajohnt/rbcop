use crate::helpers::i18n::{GETTEXT_DECORATORS, GETTEXT_NAMES, check_formatting, interpolates};
use crate::prelude::*;

pub const NAME: &str = "I18n/GetText/DecorateStringFormattingUsingInterpolation";
pub static COP: DecorateStringFormattingUsingInterpolation = DecorateStringFormattingUsingInterpolation;
pub struct DecorateStringFormattingUsingInterpolation;

impl Cop for DecorateStringFormattingUsingInterpolation {
    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE]
    }

    fn restrict_on_send(&self) -> &'static [&'static str] {
        GETTEXT_NAMES
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        check_formatting(cx, node, GETTEXT_DECORATORS, &interpolates, |name| {
            format!("'{name}' function, message string should not contain #{{}} formatting")
        });
    }
}
