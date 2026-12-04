use crate::helpers::graphql::is_bare;
use crate::prelude::*;

pub const NAME: &str = "GraphQL/GraphqlName";
pub static COP: GraphqlName = GraphqlName;
pub struct GraphqlName;

/// `` `(send nil? :graphql_name (str $_)) ``: the first such call's string, in pre-order.
fn specified_name(node: &Node) -> Option<Vec<u8>> {
    helpers::thread_safety::each_node(node).iter().find_map(|n| {
        let call = n.as_call_node().filter(|c| is_bare(c, "graphql_name"))?;
        let args = send_args(&call);
        let [arg] = args.as_slice() else { return None };
        let s = arg.as_string_node().filter(|_| !is_parser_dstr(arg))?;
        Some(s.unescaped().to_vec())
    })
}

impl Cop for GraphqlName {
    fn kinds(&self) -> &'static [usize] {
        &[kind::CLASS_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let class = node.as_class_node().unwrap();
        let specified = specified_name(node);
        let loc = node.location();
        match cx.cfg.str("EnforcedStyle") {
            Some("required") if specified.is_none() => {
                cx.add(loc.start_offset(), loc.end_offset(), "graphql_name should be configured.");
            }
            Some("only_override") => {
                // `(class (const _ $_) ...)`.to_s.sub(/Type\Z/, "")
                let path = class.constant_path();
                let name = match (path.as_constant_read_node(), path.as_constant_path_node()) {
                    (Some(c), _) => c.name().as_slice().to_vec(),
                    (_, Some(p)) => p.name().map(|n| n.as_slice().to_vec()).unwrap_or_default(),
                    _ => return,
                };
                let default = name.strip_suffix(b"Type").unwrap_or(&name);
                if specified.as_deref() == Some(default) {
                    cx.add(loc.start_offset(), loc.end_offset(), "graphql_name should be specified only for overrides.");
                }
            }
            _ => {}
        }
    }
}
