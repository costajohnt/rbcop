use crate::prelude::*;

pub const NAME: &str = "Rails/UnusedRenderContent";
pub static COP: UnusedRenderContent = UnusedRenderContent;
pub struct UnusedRenderContent;

const BODY_OPTIONS: &[&str] = &[
    "action", "body", "content_type", "file", "html", "inline", "json", "js", "layout", "plain", "raw", "template",
    "text", "xml",
];

/// NON_CONTENT_STATUS_CODES and NON_CONTENT_STATUSES: the target Rack's codes in 100..199, 204,
/// 205 and 304, and their names.
fn non_content_status(codes: &[(&str, i64)], pair: &ruby_prism::AssocNode) -> bool {
    if helpers::rails::sym_value(&pair.key()).as_deref() != Some("status") {
        return false;
    }
    let mut non_content = codes.iter().filter(|(_, c)| matches!(c, 100..=199 | 204 | 205 | 304));
    let v = pair.value();
    if let Some(s) = helpers::rails::sym_value(&v) {
        non_content.any(|(name, _)| *name == s)
    } else {
        v.as_integer_node().is_some()
            && int_literal_value(&v).is_some_and(|i| non_content.any(|(_, c)| i128::from(*c) == i))
    }
}

impl Cop for UnusedRenderContent {
    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE]
    }

    fn restrict_on_send(&self) -> &'static [&'static str] {
        &["render"]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let Some(call) = helpers::rails::send(node) else { return };
        if !helpers::rails::is_command(&call, "render") {
            return;
        }
        let args = send_args(&call);
        let pairs = helpers::rails::hash_pairs;
        let codes = helpers::rails::status_codes(cx);
        let non_content_status = |p: &ruby_prism::AssocNode| non_content_status(&codes, p);
        let target = match args.as_slice() {
            [hash] if helpers::rails::hash_elements(hash).is_some() => {
                let ps = pairs(hash);
                if !ps.iter().any(non_content_status) {
                    return;
                }
                let Some(body) = ps.iter().find(|p| {
                    helpers::rails::sym_value(&p.key()).is_some_and(|k| BODY_OPTIONS.contains(&k.as_str()))
                }) else {
                    return;
                };
                (body.location().start_offset(), body.location().end_offset())
            }
            [content, hash] if helpers::rails::hash_elements(hash).is_some() => {
                if helpers::rails::str_or_sym(content).is_none() || !pairs(hash).iter().any(non_content_status) {
                    return;
                }
                (content.location().start_offset(), content.location().end_offset())
            }
            _ => return,
        };
        cx.add(target.0, target.1, "Do not specify body content for a response with a non-content status code");
    }
}
