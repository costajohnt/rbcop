use crate::helpers::discourse as d;
use crate::prelude::*;

pub const NAME: &str = "Discourse/FabricatorShorthand";
pub static COP: FabricatorShorthand = FabricatorShorthand;
pub struct FabricatorShorthand;

/// `(send nil? :<method> (sym $_))`
fn name_of(cx: &Cx, call: &ruby_prism::CallNode, method: &str) -> Option<String> {
    let args = send_args(call);
    let [arg] = args.as_slice() else { return None };
    (call.receiver().is_none() && method_name(call) == method).then(|| d::sym(cx, arg)).flatten()
}

/// A name that is the same code after a `:`. The cop writes other names (`:"a b"`) unquoted, which
/// would turn the symbol's text into code: that correction is withheld (docs/known-gaps.md).
fn is_plain_name(name: &str) -> bool {
    let word = name.strip_suffix(['?', '!', '=']).unwrap_or(name);
    word.starts_with(|c: char| c.is_alphabetic() || c == '_') && word.chars().all(|c| c.is_alphanumeric() || c == '_')
}

impl Cop for FabricatorShorthand {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let Some((call, block)) = d::plain_block(node) else { return };
        let Some(variable) = name_of(cx, &call, "fab!") else { return };
        if block.parameters().and_then(|p| p.as_block_parameters_node()).is_some_and(|p| helpers::block_args::any(&p)) {
            return;
        }
        let Some(body) = helpers::rspec::parser_body(block.body()) else { return };
        let Some(fabricator) = helpers::rspec::send_call(&body).and_then(|c| name_of(cx, &c, "Fabricate")) else {
            return;
        };
        let (s, e) = helpers::node_types::range(node);
        let same = variable == fabricator;
        let new = if same {
            let (cs, ce) = send_range(&call);
            cx.src.slice(cs, ce).to_string()
        } else {
            format!("fab!(:{variable}, :{fabricator})")
        };
        let msg = format!("Use the fabricator shorthand: `{new}`");
        if same || (is_plain_name(&variable) && is_plain_name(&fabricator)) {
            cx.add_fix(s, e, msg, |c| c.replace(s, e, &new));
        } else {
            cx.add_withheld_fix(s, e, msg);
        }
    }
}
