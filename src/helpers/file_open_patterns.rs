//! Node patterns shared by Style/FileRead, FileWrite and FileTouch.

use crate::prelude::*;

/// Parser `(str $%SET)`: the value when it is one of `set`.
pub fn mode_str(node: &Node, set: &[&'static [u8]]) -> Option<&'static [u8]> {
    let s = node.as_string_node()?;
    if is_parser_dstr(node) {
        return None;
    }
    let v = s.unescaped();
    set.iter().find(|m| **m == v).copied()
}

/// `(block-pass (sym :name))`
pub fn is_sym_block_pass(node: &Node, name: &str) -> bool {
    node.as_block_argument_node()
        .and_then(|b| b.expression())
        .and_then(|e| e.as_symbol_node())
        .is_some_and(|s| s.unescaped() == name.as_bytes())
}

/// `(block _ (args (arg _name)) (send (lvar _name) <method> ...))`, or the same send on `_1` or `it`
/// in a numblock or itblock, on a call owning a block: the body send.
pub fn single_arg_block_send<'pr>(call: &ruby_prism::CallNode<'pr>, method: &str) -> Option<ruby_prism::CallNode<'pr>> {
    let block = call.block()?.as_block_node()?;
    let (_, name) = helpers::block_args::single_var(&block)?;
    let send = helpers::node_types::plain_call(&helpers::block_args::single_body(&block)?)?;
    if is_csend(&send) || method_name(&send) != method {
        return None;
    }
    (helpers::node_types::lvar_name(&send.receiver()?) == Some(name)).then_some(send)
}
