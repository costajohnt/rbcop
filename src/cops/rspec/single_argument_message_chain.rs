use crate::prelude::*;

pub const NAME: &str = "RSpec/SingleArgumentMessageChain";
pub static COP: SingleArgumentMessageChain = SingleArgumentMessageChain;
pub struct SingleArgumentMessageChain;

impl Cop for SingleArgumentMessageChain {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE]
    }

    fn restrict_on_send(&self) -> &'static [&'static str] {
        &["receive_message_chain", "stub_chain"]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        // (send _ {:receive_message_chain :stub_chain} $_)
        let call = node.as_call_node().unwrap();
        let method = method_name(&call);
        if is_csend(&call) || !matches!(method, "receive_message_chain" | "stub_chain") {
            return;
        }
        let [arg] = &send_args(&call)[..] else { return };
        // valid_usage?: an array never is; a hash unless it is one pair whose key is no chain;
        // anything else when it is a chain
        // chain?: `!message.literal? || message.to_s.include?('.')` (the s-expression)
        let src = cx.src;
        let chain = |n: &Node| !helpers::literal_node::literal(n) || helpers::rspec::skey(src, Some(n)).contains('.');
        let sel = call.message_loc().unwrap();
        let (ss, se) = (sel.start_offset(), sel.end_offset());
        if arg.as_array_node().is_some() {
            let msg = format!("Pass the messages as separate arguments to `{method}` instead of wrapping them in an array.");
            cx.add_with(ss, se, msg, false);
            return;
        }
        // single_key_hash?: (hash pair)
        let pair = match helpers::rails::hash_elements(arg) {
            Some(elems) => match &elems[..] {
                [el] if el.as_assoc_node().is_some() => Some(el.as_assoc_node().unwrap()),
                _ => return,
            },
            None => None,
        };
        let valid = match &pair {
            Some(p) => chain(&p.key()),
            None => chain(arg),
        };
        if valid {
            return;
        }
        let replacement = if method == "receive_message_chain" { "receive" } else { "stub" };
        let msg = format!("Use `{replacement}` instead of calling `{method}` with a single argument.");
        // autocorrect_hash_arg: everything after the selector becomes `(key).and_return(value)`
        let hash_edit = pair.map(|pair| {
            let key = pair.key();
            // key_to_arg: `node.value.inspect` for a symbol
            let key_text = if helpers::rspec::is_sym(cx, &key) {
                helpers::ruby_string::symbol_inspect(key.as_symbol_node().unwrap().unescaped())
            } else {
                // a `"#{x}": v` label key ends before its colon
                let label = key.as_interpolated_symbol_node().and_then(|k| k.closing_loc()).is_some_and(|c| c.as_slice() == b"\":");
                let text = node_text(&key);
                if label { text.strip_suffix(':').unwrap_or(text).to_string() } else { text.to_string() }
            };
            (send_range(&call).1, format!("({key_text}).and_return({})", helpers::rails::pair_value_source(&pair)))
        });
        cx.add_fix(ss, se, msg, |c| {
            c.replace(ss, se, replacement);
            if let Some((end, text)) = &hash_edit {
                c.replace(se, *end, text);
            }
        });
    }
}
