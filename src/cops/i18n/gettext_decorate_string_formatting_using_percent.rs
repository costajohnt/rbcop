use crate::helpers::i18n::{GETTEXT_DECORATORS, GETTEXT_NAMES, check_formatting};
use crate::prelude::*;

pub const NAME: &str = "I18n/GetText/DecorateStringFormattingUsingPercent";
pub static COP: DecorateStringFormattingUsingPercent = DecorateStringFormattingUsingPercent;
pub struct DecorateStringFormattingUsingPercent;

/// `SUPPORTED_FORMATS.any? { |format| str.match(/%([-+])?[0-9]*(\.[0-9]*)?#{format}/) }`
static FORMAT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"%[-+]?[0-9]*(?:\.[0-9]*)?[bBdiouxXeEfgGaAcps]").unwrap());

impl Cop for DecorateStringFormattingUsingPercent {
    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE]
    }

    fn restrict_on_send(&self) -> &'static [&'static str] {
        GETTEXT_NAMES
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        check_formatting(cx, node, GETTEXT_DECORATORS, &|s| FORMAT.is_match(s), |name| {
            format!("'{name}' function, message string should not contain sprintf style formatting (ie %s)")
        });
    }
}
