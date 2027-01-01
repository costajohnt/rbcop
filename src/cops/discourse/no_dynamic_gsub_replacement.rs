use crate::prelude::*;

pub const NAME: &str = "Discourse/NoDynamicGsubReplacement";
pub static COP: NoDynamicGsubReplacement = NoDynamicGsubReplacement;
pub struct NoDynamicGsubReplacement;

/// safe_replacement?: a literal of a type in SAFE_LITERAL_TYPES, or a `dstr` of plain strings only
/// (adjacent or multi-line literals).
fn is_safe(node: &Node) -> bool {
    if let Some(s) = node.as_interpolated_string_node() {
        return s.parts().iter().all(|p| match p {
            Node::StringNode { .. } => true,
            Node::InterpolatedStringNode { .. } => is_safe(&p),
            _ => false,
        });
    }
    // `__ENCODING__` is a parser `const`; a multi-line plain literal a `dstr` of `str`s.
    matches!(node, Node::StringNode { .. } | Node::BlockArgumentNode { .. } | Node::SourceEncodingNode { .. })
        || (matches!(
            helpers::literal_node::parser_type(node),
            "str" | "hash" | "const" | "int" | "float" | "rational" | "complex" | "sym" | "true" | "false" | "nil"
        ) && !matches!(node, Node::SymbolNode { .. } if is_parser_dsym(node, f64::INFINITY)))
}

impl Cop for NoDynamicGsubReplacement {
    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        // on_csend too
        let call = node.as_call_node().unwrap();
        let method = method_name(&call);
        if call.receiver().is_none() || !matches!(method, "gsub" | "gsub!" | "sub" | "sub!") {
            return;
        }
        let args = send_args(&call);
        let [_, replacement] = args.as_slice() else { return };
        if is_safe(replacement) {
            return;
        }
        let (s, e) = helpers::node_types::range(replacement);
        cx.add(
            s,
            e,
            format!(
                "Use block form (`{method}(pattern) {{ replacement }}`) instead of a dynamic \
                 replacement argument. String replacements interpret `\\&`, `\\'`, `` \\` ``, `\\+`, \
                 and `\\1` as regex backreferences, allowing untrusted input to duplicate surrounding \
                 content or amplify output."
            ),
        );
    }
}
