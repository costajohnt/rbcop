use crate::helpers::graphql::{correct_order, declaration, field_name, parent_block, parser_block_at, swap_range, walk};
use crate::helpers::node_types::plain_block_params;
use crate::prelude::*;

pub const NAME: &str = "GraphQL/OrderedFields";
pub static COP: OrderedFields = OrderedFields;
pub struct OrderedFields;

struct Field {
    name: String,
    range: (usize, usize),
    declaration: (usize, usize),
    /// The range of the `block` that is the field's parser parent.
    parent_block: Option<(usize, usize)>,
}

/// field_declarations: each `field` definition under `root` (one with a block is the block) whose
/// ancestors satisfy `keep`.
fn fields(cx: &Cx, root: &Node, keep: &dyn Fn(&[Node]) -> bool) -> Vec<Field> {
    let t = cx.src.target_ruby;
    let mut out = Vec::new();
    walk(root, &mut |n, anc| {
        let Some(call) = n.as_call_node() else { return };
        let Some(name) = field_name(&call, t) else { return };
        if !keep(anc) {
            return;
        }
        let block = call.block().and_then(|b| b.as_block_node()).is_some_and(|b| plain_block_params(b.parameters()));
        let range = if block { helpers::node_types::range(n) } else { send_range(&call) };
        out.push(Field { name, range, declaration: declaration(cx.src, n, range), parent_block: parent_block(anc) });
    });
    out
}

fn check(cx: &mut Cx, fields: Vec<Field>) {
    let src = cx.src;
    let groups = !matches!(cx.cfg.get("Groups"), Some(Value::Bool(false)));
    for pair in fields.windows(2) {
        let (prev, cur) = (&pair[0], &pair[1]);
        let first_line = src.line_of(cur.range.0);
        let consecutive = !groups
            || src.line_of(prev.range.1) + 1 == first_line
            || prev.parent_block.is_some_and(|(_, e)| src.line_of(e) + 1 == first_line);
        if !consecutive || correct_order(cx.cfg, &prev.name, &cur.name) {
            continue;
        }
        let msg = format!(
            "Fields should be sorted in an alphabetical order within their section. Field `{}` should appear before `{}`.",
            cur.name, prev.name
        );
        let (cd, pd) = (cur.declaration, prev.declaration);
        cx.add_fix(cur.range.0, cur.range.1, msg, |c| swap_range(c, src, cd, pd));
    }
}

/// The indices of the parser `block` ancestors (BlockNode without numbered parameters, lambda).
fn blocks(anc: &[Node]) -> Vec<(usize, String)> {
    (0..anc.len()).filter_map(|i| parser_block_at(anc, i).map(|(_, m)| (i, m))).collect()
}

impl Cop for OrderedFields {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::CLASS_NODE, kind::MODULE_NODE, kind::CALL_NODE, kind::LAMBDA_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        if node.as_class_node().is_some() || node.as_module_node().is_some() {
            // direct_child_field?: no class or module in between, and every block in between a
            // `field` block.
            let keep = |anc: &[Node]| {
                !anc.iter().skip(1).any(|a| a.as_class_node().is_some() || a.as_module_node().is_some())
                    && blocks(anc).iter().all(|(_, m)| m == "field")
            };
            let found = fields(cx, node, &keep);
            return check(cx, found);
        }
        // on_block: a block (not a `field` one) inside a class or module.
        let is_block = match node.as_call_node() {
            Some(c) => {
                c.block().and_then(|b| b.as_block_node()).is_some_and(|b| plain_block_params(b.parameters()))
                    && method_name(&c) != "field"
            }
            None => true,
        };
        if !is_block || !cx.ancestors.iter().any(|a| a.as_class_node().is_some() || a.as_module_node().is_some()) {
            return;
        }
        let lambda = node.as_lambda_node().is_some();
        // f.each_ancestor(:block).first == node
        let keep = |anc: &[Node]| {
            let inner = blocks(anc);
            match inner.last() {
                Some(&(i, _)) => i == if lambda { 0 } else { 1 },
                None => false,
            }
        };
        let found = fields(cx, node, &keep);
        check(cx, found);
    }
}
