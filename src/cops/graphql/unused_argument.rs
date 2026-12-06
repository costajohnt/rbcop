use crate::helpers::graphql::{argument_keyword, argument_name, walk};
use crate::helpers::node_types::plain_block_params;
use crate::prelude::*;
use ruby_prism::{CallNode, Visit};

pub const NAME: &str = "GraphQL/UnusedArgument";
pub static COP: UnusedArgument = UnusedArgument;
pub struct UnusedArgument;

/// find_declared_arg_nodes: `argument` sends under the class, not inside defs, classes, modules,
/// blocks or lambdas.
struct Declared<'pr> {
    target_ruby: f64,
    found: Vec<CallNode<'pr>>,
}

impl<'pr> Visit<'pr> for Declared<'pr> {
    fn visit_def_node(&mut self, _: &ruby_prism::DefNode<'pr>) {}
    fn visit_class_node(&mut self, _: &ruby_prism::ClassNode<'pr>) {}
    fn visit_module_node(&mut self, _: &ruby_prism::ModuleNode<'pr>) {}
    fn visit_lambda_node(&mut self, _: &ruby_prism::LambdaNode<'pr>) {}

    fn visit_call_node(&mut self, node: &CallNode<'pr>) {
        let block = node.block().and_then(|b| b.as_block_node());
        if block.as_ref().is_some_and(|b| plain_block_params(b.parameters())) {
            return;
        }
        let call = node.as_node().as_call_node().unwrap();
        if argument_name(&call, self.target_ruby).is_some() {
            self.found.push(call);
            // A numblock's body is searched too.
            if let Some(b) = block
                && let Some(body) = b.body()
            {
                self.visit(&body);
            }
            return;
        }
        ruby_prism::visit_call_node(self, node);
    }
}

impl Cop for UnusedArgument {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::CLASS_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let class = node.as_class_node().unwrap();
        let t = cx.src.target_ruby;
        // `(def {:resolve | :authorized?} (args ...) ...)` whose class is this one, first in pre-order
        let mut resolve: Option<(usize, usize)> = None;
        walk(node, &mut |n, anc| {
            if resolve.is_some() {
                return;
            }
            let Some(d) = n.as_def_node() else { return };
            if d.receiver().is_none()
                && matches!(d.name().as_slice(), b"resolve" | b"authorized?")
                && !anc.iter().skip(1).any(|a| a.as_class_node().is_some())
            {
                resolve = Some(helpers::node_types::range(n));
            }
        });
        let Some(range) = resolve else { return };
        let def = helpers::thread_safety::each_node(node)
            .into_iter()
            .find(|n| n.as_def_node().is_some() && helpers::node_types::range(n) == range)
            .unwrap();
        let def = def.as_def_node().unwrap();
        let params: Vec<Node> = def.parameters().map_or_else(Vec::new, |p| parameter_nodes(&p));
        if params.iter().any(|p| {
            matches!(
                p,
                Node::RequiredParameterNode { .. }
                    | Node::KeywordRestParameterNode { .. }
                    | Node::ForwardingParameterNode { .. }
            )
        }) {
            return;
        }
        let mut declared = Declared { target_ruby: t, found: Vec::new() };
        declared.visit(&class.constant_path());
        if let Some(s) = class.superclass() {
            declared.visit(&s);
        }
        if let Some(b) = class.body() {
            declared.visit(&b);
        }
        if declared.found.is_empty() {
            return;
        }
        let kwargs: Vec<String> = params
            .iter()
            .filter_map(|p| match p {
                Node::RequiredKeywordParameterNode { .. } => Some(p.as_required_keyword_parameter_node()?.name()),
                Node::OptionalKeywordParameterNode { .. } => Some(p.as_optional_keyword_parameter_node()?.name()),
                _ => None,
            })
            .map(|n| String::from_utf8_lossy(n.as_slice()).into_owned())
            .collect();
        let mut unresolved: Vec<Option<String>> = Vec::new();
        for c in &declared.found {
            let name = argument_name(c, t).unwrap();
            let k = argument_keyword(c, &name, t);
            if !unresolved.contains(&k) && !k.as_ref().is_some_and(|k| kwargs.contains(k)) {
                unresolved.push(k);
            }
        }
        if unresolved.is_empty() {
            return;
        }
        let list = unresolved.iter().map(|k| format!("{}:", k.as_deref().unwrap_or(""))).collect::<Vec<_>>().join(", ");
        let method = String::from_utf8_lossy(def.name().as_slice()).into_owned();
        let msg = format!(
            "Argument{} `{list}` should be listed in the {method} signature.",
            if unresolved.len() == 1 { "" } else { "s" }
        );
        let src = cx.src;
        let (at, text) = match params.iter().map(|p| p.location().end_offset()).max() {
            Some(end) => ((end, end), format!(", {list}")),
            None => {
                // `loc.keyword.end.resize(method_name.size + 1)`: name length in characters
                let kw_end = def.def_keyword_loc().end_offset();
                let chars = method.chars().count() + 1;
                let end = src.text[kw_end..].char_indices().nth(chars).map_or(src.text.len(), |(i, _)| kw_end + i);
                ((kw_end, end), format!("({list})"))
            }
        };
        cx.add_fix(range.0, range.1, msg, |c| c.insert_after(at.0, at.1, &text));
    }
}
