use crate::helpers::discourse as d;
use crate::prelude::*;

pub const NAME: &str = "Discourse/Services/EmptyLinesAroundBlocks";
pub static COP: EmptyLinesAroundBlocks = EmptyLinesAroundBlocks;
pub struct EmptyLinesAroundBlocks;

#[derive(Default)]
struct State {
    /// @service: set for the rest of the file once a service class is seen.
    service: bool,
    /// The blocks a correction added a line around. The gem keeps one list for both sides
    /// (`corrected_after` returns `@corrected_before`), and `exclude?` compares nodes structurally.
    corrected: Vec<String>,
}

impl Cop for EmptyLinesAroundBlocks {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::CLASS_NODE, kind::CALL_NODE, kind::LAMBDA_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        if let Some(class) = node.as_class_node() {
            if d::includes_service_base(&class) {
                cx.state::<State>().service = true;
            }
            return;
        }
        if !cx.state::<State>().service {
            return;
        }
        // `(block (send nil? _) ...)`; parser's `-> {}` is a block on `(send nil :lambda)`.
        if let Some(call) = node.as_call_node()
            && !(call.receiver().is_none() && send_args(&call).is_empty())
        {
            return;
        }
        let Some((_, end)) = d::block_delimiters(node).filter(|_| !d::is_single_line_block(cx, node)) else { return };
        let Some((siblings, i)) = d::begin_siblings(cx.ancestors, node) else { return };
        let (s, e) = helpers::node_types::range(node);
        let line = cx.src.line_of(s);
        // `processed_source[line - 2]`: on line 1 that is the file's last line.
        let above = if line >= 2 { cx.src.lines.get(line - 2) } else { cx.src.lines.last() };
        let missing_before = i > 0 && above.is_some_and(|l| !d::blank(l));
        let missing_after = i + 1 < siblings.len() && !d::blank_after(cx, cx.src.line_of(end.start_offset()));
        if !missing_before && !missing_after {
            return;
        }
        let (mut before, mut after) = (false, false);
        if cx.block_runs(s, e) {
            let src = cx.src;
            let key = |n: &Node| helpers::rspec::skey(src, Some(n));
            let own = key(node);
            let left = missing_before.then(|| key(&siblings[i - 1]));
            let right = missing_after.then(|| key(&siblings[i + 1]));
            let corrected = &mut cx.state::<State>().corrected;
            if left.is_some_and(|l| !corrected.contains(&l)) {
                corrected.push(own.clone());
                before = true;
            }
            if right.is_some_and(|r| !corrected.contains(&r)) {
                corrected.push(own);
                after = true;
            }
        }
        let line_start = cx.src.line_start(line);
        cx.add_fix(s, e, "Add empty lines around a step block.", |c| {
            if before {
                c.insert_before(line_start, e, "\n");
            }
            if after {
                c.insert_after(end.start_offset(), end.end_offset(), "\n");
            }
        });
    }
}
