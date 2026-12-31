use crate::prelude::*;

pub const NAME: &str = "RSpec/RepeatedIncludeExample";
pub static COP: RepeatedIncludeExample = RepeatedIncludeExample;
pub struct RepeatedIncludeExample;

/// (signature, (send range, shared examples name source))
type Item = (String, ((usize, usize), String));


impl Cop for RepeatedIncludeExample {
    fn kinds(&self) -> &'static [usize] {
        &[kind::STATEMENTS_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let Some(stmts) = helpers::rspec::begin_statements(cx, node) else { return };
        let l = helpers::rspec::lang(cx);
        // include_call: {$(send nil? #Includes.examples _ ...) (any_block $(send nil? #Includes.examples _ ...) ...)}
        // NodePattern checks the arity before it calls the predicate.
        let includes: Vec<ruby_prism::CallNode> = stmts
            .iter()
            .filter_map(|s| s.as_call_node())
            .filter(|c| c.receiver().is_none() && !send_args(c).is_empty() && l.inc_examples.has(method_name(c)))
            .collect();
        let src = cx.src;
        let items: Vec<Item> = includes
            .iter()
            .filter(|c| send_args(c).iter().all(|a| helpers::rspec::recursive_literal_or_const(a)))
            .map(|c| {
                let args = send_args(c);
                let name = node_text(&args[0]).to_string();
                (format!("{}|{}", helpers::rspec::skeys(src, &args), block_key(src, c)), (send_range(c), name))
            })
            .collect();
        for group in helpers::rspec::repeated_groups(items) {
            let lines: Vec<usize> = group.iter().map(|((s, _), _)| src.line_of(*s)).collect();
            for ((s, e), name) in &group {
                let me = src.line_of(*s);
                let others: Vec<usize> = lines.iter().copied().filter(|&l| l != me).collect();
                let msg = format!("Repeated include of shared_examples {name} on line(s) {}", helpers::rspec::lines_list(&others));
                cx.add(*s, *e, msg);
            }
        }
    }
}

/// signature's `call.block_node&.children&.drop(1)`: a structural key of the customization
/// block's parameters and body (`nil` without a block). The block's s-expression holds its send
/// on the second line (`  (send nil :name`), which is not part of the key.
fn block_key(src: &crate::source::Source, call: &ruby_prism::CallNode) -> String {
    if helpers::rspec::block_of(call).is_none() {
        return "nil".to_string();
    }
    match helpers::parser_sexp::sexp(&call.as_node(), src) {
        Some(sexp) => {
            let mut lines = sexp.split('\n');
            let head = lines.next().unwrap_or_default();
            lines.next();
            format!("{head}\n{}", lines.collect::<Vec<_>>().join("\n"))
        }
        // a subtree the printer does not know: the block's text
        None => format!("?{}", src.slice(send_range(call).1, helpers::rspec::node_range(&call.as_node()).1)),
    }
}
