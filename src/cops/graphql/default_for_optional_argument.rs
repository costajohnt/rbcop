use crate::helpers::graphql::{argument_keyword, argument_name, field_name, kwarg, resolver_method_name};
use crate::helpers::node_types::plain_block_params;
use crate::prelude::*;
use ruby_prism::{CallNode, DefNode, Visit};

pub const NAME: &str = "GraphQL/DefaultForOptionalArgument";
pub static COP: DefaultForOptionalArgument = DefaultForOptionalArgument;
pub struct DefaultForOptionalArgument;

/// `each_in_scope`: the defs, sends and blocks under a node, not entering classes, modules and
/// singleton classes (nor, with `stop_at_block`, block bodies).
struct Scope<'pr> {
    stop_at_block: bool,
    defs: Vec<DefNode<'pr>>,
    sends: Vec<CallNode<'pr>>,
    blocks: Vec<CallNode<'pr>>,
}

impl<'pr> Scope<'pr> {
    fn of(node: Option<Node<'pr>>, stop_at_block: bool) -> Self {
        let mut s = Scope { stop_at_block, defs: Vec::new(), sends: Vec::new(), blocks: Vec::new() };
        if let Some(n) = node {
            s.visit(&n);
        }
        s
    }
}

impl<'pr> Visit<'pr> for Scope<'pr> {
    fn visit_class_node(&mut self, _: &ruby_prism::ClassNode<'pr>) {}
    fn visit_module_node(&mut self, _: &ruby_prism::ModuleNode<'pr>) {}
    fn visit_singleton_class_node(&mut self, _: &ruby_prism::SingletonClassNode<'pr>) {}

    fn visit_def_node(&mut self, node: &DefNode<'pr>) {
        if node.receiver().is_none() {
            self.defs.push(node.as_node().as_def_node().unwrap());
        }
        ruby_prism::visit_def_node(self, node);
    }

    fn visit_lambda_node(&mut self, node: &ruby_prism::LambdaNode<'pr>) {
        if !self.stop_at_block {
            ruby_prism::visit_lambda_node(self, node);
        }
    }

    fn visit_call_node(&mut self, node: &CallNode<'pr>) {
        let call = node.as_node().as_call_node().unwrap();
        if !is_csend(&call) {
            self.sends.push(node.as_node().as_call_node().unwrap());
        }
        let block = node.block().and_then(|b| b.as_block_node());
        if block.as_ref().is_some_and(|b| plain_block_params(b.parameters())) {
            self.blocks.push(call);
        }
        if self.stop_at_block && block.is_some() {
            if let Some(r) = node.receiver() {
                self.visit(&r);
            }
            if let Some(a) = node.arguments() {
                self.visit_arguments_node(&a);
            }
            return;
        }
        ruby_prism::visit_call_node(self, node);
    }
}

/// optional_keywords: the keywords of `required: false` arguments without `default_value:`.
fn optional_keywords(sends: &[CallNode], t: f64) -> Vec<Option<String>> {
    sends
        .iter()
        .filter_map(|c| {
            let name = argument_name(c, t)?;
            let optional = kwarg(c, "required", t).is_some_and(|p| p.value().as_false_node().is_some());
            (optional && kwarg(c, "default_value", t).is_none()).then(|| argument_keyword(c, &name, t))
        })
        .collect()
}

impl Cop for DefaultForOptionalArgument {
    fn kinds(&self) -> &'static [usize] {
        &[kind::CLASS_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let class = node.as_class_node().unwrap();
        let t = cx.src.target_ruby;
        let Some(body) = class.body() else { return };
        let all = Scope::of(Some(body), false);
        // definitions_in: the first def of each name
        let def_named = |name: &str| all.defs.iter().find(|d| d.name().as_slice() == name.as_bytes());
        let mut offenses: Vec<(usize, usize, String)> = Vec::new();
        let mut check = |def: Option<&DefNode>, keywords: &[Option<String>]| {
            let Some(def) = def else { return };
            let Some(params) = def.parameters() else { return };
            for p in params.keywords().iter() {
                let Some(k) = p.as_required_keyword_parameter_node() else { continue };
                let name = String::from_utf8_lossy(k.name().as_slice()).into_owned();
                if keywords.iter().any(|kw| kw.as_deref() == Some(name.as_str())) {
                    let (s, e) = helpers::node_types::range(&p);
                    let method = String::from_utf8_lossy(def.name().as_slice()).into_owned();
                    offenses.push((
                        s,
                        e,
                        format!("Optional argument `{name}` has no default value in `{method}`, so omitting it raises ArgumentError."),
                    ));
                }
            }
        };
        if !all.defs.is_empty() {
            let class_args = Scope::of(class.body(), true).sends;
            let keywords = optional_keywords(&class_args, t);
            if !keywords.is_empty() {
                for m in ["resolve", "authorized?"] {
                    check(def_named(m), &keywords);
                }
            }
            for block_call in &all.blocks {
                let Some(name) = field_name(block_call, t) else { continue };
                if kwarg(block_call, "resolver", t).is_some() {
                    continue;
                }
                let block = block_call.block().unwrap().as_block_node().unwrap();
                let keywords = optional_keywords(&Scope::of(block.body(), false).sends, t);
                if keywords.is_empty() {
                    continue;
                }
                check(def_named(&resolver_method_name(block_call, &name, t)), &keywords);
            }
        }
        for (s, e, msg) in offenses {
            cx.add(s, e, msg);
        }
    }
}
