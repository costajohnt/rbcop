use crate::prelude::*;

pub const NAME: &str = "RSpec/LeadingSubject";
pub static COP: LeadingSubject = LeadingSubject;
pub struct LeadingSubject;

fn offending(l: &helpers::rspec::Language, n: &Node) -> bool {
    use helpers::rspec::*;
    let_(l, n) || hook(l, n) || example(l, n) || spec_group(l, n) || include_(l, n)
}

/// The body of a parser `any_block` node (`super` blocks and `-> { }` included); None for other nodes.
fn any_block_body<'pr>(n: &Node<'pr>) -> Option<Option<Node<'pr>>> {
    if let Some(l) = n.as_lambda_node() {
        return Some(l.body());
    }
    let block = match n {
        Node::SuperNode { .. } => n.as_super_node().unwrap().block()?.as_block_node(),
        Node::ForwardingSuperNode { .. } => n.as_forwarding_super_node().unwrap().block(),
        _ => helpers::rspec::block_of(&n.as_call_node()?),
    };
    block.map(|b| b.body())
}

impl Cop for LeadingSubject {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let l = helpers::rspec::lang(cx);
        if !helpers::rspec::subject(&l, node) || !helpers::rspec::inside_example_group(&l, cx.ancestors, node) {
            return;
        }
        // node.each_ancestor(:any_block).first.body
        let Some(body) = cx.ancestors.iter().rev().find_map(any_block_body) else { return };
        // `body.each_child_node`: a `begin`'s statements, else the parts of the one statement
        let siblings = if helpers::rspec::is_begin_body(&body) {
            helpers::rspec::body_children(body)
        } else {
            helpers::rspec::parser_body(body).map(|s| helpers::rspec::child_nodes(&s)).unwrap_or_default()
        };
        // preceding_siblings: a subject that is no sibling itself (`subject { } if c`) never stops
        // the walk, so a later example is an offender too (and a nil Language list raises there)
        let key = helpers::rspec::node_range(node);
        let is_node = |s: &Node| s.as_call_node().is_some() && helpers::rspec::node_range(s) == key;
        let preceding: Vec<&Node> = siblings.iter().take_while(|s| !is_node(s)).collect();
        let Some(offender) = preceding.iter().find(|s| offending(&l, s)) else { return };
        let name = method_name(&offender.as_call_node().unwrap()).to_string();
        // move_target: the first offender after the last other subject
        let mut target = None;
        for s in preceding.iter().rev().take_while(|s| !helpers::rspec::subject(&l, s)) {
            if offending(&l, s) {
                target = Some(s);
            }
        }
        let mv = target.map(|t| helpers::rspec::MoveNode::new(cx.src, &cx.ancestors[0], node, t, false));
        let (s, e) = key;
        cx.add_fix(s, e, format!("Declare `subject` above any other `{name}` declarations."), |c| {
            if let Some(mv) = &mv {
                mv.apply(c);
            }
        });
    }
}
