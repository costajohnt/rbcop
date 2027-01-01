use crate::prelude::*;

pub const NAME: &str = "Layout/EmptyLinesAroundAccessModifier";
pub static COP: EmptyLinesAroundAccessModifier = EmptyLinesAroundAccessModifier;
pub struct EmptyLinesAroundAccessModifier;

/// RuboCop's instance variables, set by on_class/on_module/on_sclass/on_block in traversal
/// order and never reset (so a nested class seen earlier leaks into a later modifier).
#[derive(Default)]
struct State {
    class_lines: Option<(usize, usize)>,
    block_line: Option<usize>,
}

static COMMENT_LINE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[ \t\r\n\x0c\x0b]*#").unwrap());

fn blank(line: &str) -> bool {
    helpers::ruby_string::strip(line).is_empty()
}

#[derive(PartialEq, Clone, Copy)]
enum Shape {
    Begin,
    KwBegin,
    If,
    Block,
    Other,
}

/// The parser parent of a statement: its index in the Prism ancestors, its type, and the statements
/// it holds (for a `begin`, its children).
struct Parent {
    index: usize,
    shape: Shape,
    children: Vec<(usize, usize)>,
}

/// The parser parent of `anc[i]` (of the visited node when `i == anc.len()`).
fn parent_of(anc: &[Node], i: usize) -> Option<Parent> {
    // A kwbegin with rescue/ensure holds one `rescue`/`ensure` node.
    let kwbegin = |n: &Node| {
        n.as_begin_node().is_some_and(|b| {
            b.begin_keyword_loc().is_some() && b.rescue_clause().is_none() && b.ensure_clause().is_none()
        })
    };
    let mut children = Vec::new();
    for j in (0..i).rev() {
        let shape = match kind::of(&anc[j]) {
            kind::STATEMENTS_NODE => {
                let stmts = anc[j].as_statements_node().unwrap();
                children = stmts.body().iter().map(|n| helpers::node_types::range(&n)).collect();
                // Parentheses and `begin` hold several statements themselves.
                if children.len() < 2 || j > 0 && (anc[j - 1].as_parentheses_node().is_some() || kwbegin(&anc[j - 1])) {
                    continue;
                }
                Shape::Begin
            }
            kind::ELSE_NODE | kind::PROGRAM_NODE => continue,
            kind::PARENTHESES_NODE => Shape::Begin,
            kind::BEGIN_NODE if kwbegin(&anc[j]) => Shape::KwBegin,
            kind::IF_NODE | kind::UNLESS_NODE => Shape::If,
            kind::BLOCK_NODE | kind::LAMBDA_NODE => Shape::Block,
            _ => Shape::Other,
        };
        return Some(Parent { index: j, shape, children });
    }
    None
}

/// inside_block?
fn inside_block(anc: &[Node], parent: Option<&Parent>) -> bool {
    parent.is_some_and(|p| {
        p.shape == Shape::Block
            || p.shape == Shape::Begin && parent_of(anc, p.index).is_some_and(|g| g.shape == Shape::Block)
    })
}

/// wraps_on_the_same_line?
fn wraps_on_the_same_line(src: &crate::source::Source, anc: &[Node], parent: &Parent) -> bool {
    let node = &anc[parent.index];
    match parent.shape {
        Shape::If => helpers::if_node::cond(node).is_some_and(|c| c.modifier() || c.ternary()),
        // A `begin` without delimiters is a StatementsNode.
        Shape::Begin | Shape::KwBegin => {
            let (start, end) = helpers::node_types::range(node);
            node.as_statements_node().is_none() && src.line_of(start) == src.line_of(end)
        }
        _ => false,
    }
}

/// The right sibling of the visited node: the next statement, or the other branch of an `if`
/// (parser keeps an `unless`'s `else` body before its main body).
fn right_sibling<'pr>(anc: &[Node<'pr>], start: usize) -> Option<Node<'pr>> {
    let one = |s: Option<ruby_prism::StatementsNode<'pr>>| {
        let s = s?;
        if s.body().len() == 1 { s.body().iter().next() } else { Some(s.as_node()) }
    };
    let n = anc.len();
    let stmts = anc.last()?.as_statements_node()?;
    if stmts.body().len() > 1 {
        return stmts.body().iter().skip_while(|s| s.location().start_offset() != start).nth(1);
    }
    let parent = anc.get(n.checked_sub(2)?)?;
    if parent.as_else_node().is_some() {
        return one(anc.get(n.checked_sub(3)?)?.as_unless_node()?.statements());
    }
    let next = parent.as_if_node()?.subsequent()?;
    match next.as_else_node() {
        Some(e) => one(e.statements()),
        None => Some(next),
    }
}

/// `bare_access_modifier_declaration?`
fn bare_declaration(node: &Node) -> bool {
    node.as_call_node().is_some_and(|c| {
        c.receiver().is_none()
            && c.arguments().is_none()
            && c.block().is_none()
            && matches!(method_name(&c), "public" | "protected" | "private" | "module_function")
    })
}

impl Cop for EmptyLinesAroundAccessModifier {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[
            kind::CLASS_NODE,
            kind::MODULE_NODE,
            kind::SINGLETON_CLASS_NODE,
            kind::CALL_NODE,
            kind::SUPER_NODE,
            kind::FORWARDING_SUPER_NODE,
            kind::LAMBDA_NODE,
        ]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let src = cx.src;
        let line = |off: usize| src.line_of(off);
        let loc = node.location();
        let (start, end) = (loc.start_offset(), loc.end_offset());
        // A parser block node is visited before its call; Prism visits the call first, so record
        // the block at the call (its range starts where the call does).
        let block = match kind::of(node) {
            kind::CALL_NODE => node.as_call_node().unwrap().block(),
            kind::SUPER_NODE => node.as_super_node().unwrap().block(),
            kind::FORWARDING_SUPER_NODE => node.as_forwarding_super_node().unwrap().block().map(|b| b.as_node()),
            _ => None,
        };
        if block.is_some_and(|b| b.as_block_node().is_some()) || kind::of(node) == kind::LAMBDA_NODE {
            cx.state::<State>().block_line = Some(line(start));
        }
        match kind::of(node) {
            kind::CLASS_NODE => {
                let first = node.as_class_node().unwrap().superclass().map_or(start, |s| s.location().start_offset());
                cx.state::<State>().class_lines = Some((line(first), line(end)));
            }
            kind::MODULE_NODE => cx.state::<State>().class_lines = Some((line(start), line(end))),
            kind::SINGLETON_CLASS_NODE => {
                let first = node.as_singleton_class_node().unwrap().expression().location().start_offset();
                cx.state::<State>().class_lines = Some((line(first), line(end)));
            }
            kind::CALL_NODE => self.check(cx, node),
            _ => {}
        }
    }
}

impl EmptyLinesAroundAccessModifier {
    fn check(&self, cx: &mut Cx, node: &Node) {
        let call = node.as_call_node().unwrap();
        let name = method_name(&call);
        if !bare_declaration(node) || !helpers::macro_scope::is_macro(&call, cx.ancestors) {
            return;
        }
        let src = cx.src;
        let loc = node.location();
        let first_line = src.line_of(loc.start_offset());
        let last_line = src.line_of(loc.end_offset());
        let anc = cx.ancestors;
        let sibling = right_sibling(anc, loc.start_offset());
        if sibling.as_ref().is_some_and(|n| src.line_of(n.location().start_offset()) == first_line) {
            return;
        }

        let state = cx.state::<State>();
        let (class_lines, block_line) = (state.class_lines, state.block_line);
        let block_start = |l: usize| block_line.is_some_and(|b| l == b + 1);
        let class_def = |l: usize| class_lines.is_some_and(|(f, _)| l == f + 1);
        let body_end = |l: usize| class_lines.is_some_and(|(_, e)| l + 1 == e);
        let lines = &src.lines;
        let previous_line_empty = {
            // `processed_source[0..(send_line - 2)]`: on line 1 that is `[0..-1]`, every line, so the
            // file's last non-comment line decides (blank only when the file ends in a newline).
            let upto = if first_line == 1 { lines.len() } else { (first_line - 1).min(lines.len()) };
            let prev = lines[..upto].iter().rev().find(|l| !COMMENT_LINE.is_match(l));
            prev.is_none_or(|p| block_start(first_line) || class_def(first_line) || blank(p))
        };
        // next_line_empty?: `nil.blank?` raises in RuboCop past the last line, so no offense there.
        let next_line_empty = if body_end(last_line) {
            true
        } else {
            match lines.get(last_line) {
                Some(l) => blank(l),
                None => return,
            }
        };
        // for_enabled_cop('Layout/EmptyLinesAroundBlockBody')['EnforcedStyle']
        let block_style = helpers::alignment::enabled_cop_str(cx, "Layout/EmptyLinesAroundBlockBody", "EnforcedStyle");
        let parent = parent_of(anc, anc.len());
        // removable_blank_line_after?
        let trailing_in_block =
            sibling.is_none() && block_style.as_deref() == Some("empty_lines") && inside_block(anc, parent.as_ref());
        let removable = !sibling.is_some_and(|s| bare_declaration(&s))
            && !trailing_in_block
            && lines.get(last_line).is_some_and(|l| blank(l))
            && lines[last_line..].iter().any(|l| !blank(l));

        let style = cx.cfg.str("EnforcedStyle").unwrap_or("around");
        let modifier = name;
        let (ok, msg) = match style {
            "around" => {
                let msg = if block_start(first_line) || class_def(first_line) {
                    format!("Keep a blank line after `{modifier}`.")
                } else {
                    format!("Keep a blank line before and after `{modifier}`.")
                };
                (previous_line_empty && next_line_empty, msg)
            }
            "only_before" => {
                let special = matches!(name, "private" | "protected");
                let ok = !(special && removable) && previous_line_empty;
                let msg = if removable {
                    format!("Remove a blank line after `{modifier}`.")
                } else {
                    format!("Keep a blank line before `{modifier}`.")
                };
                (ok, msg)
            }
            _ => return,
        };
        if ok {
            return;
        }

        // [Correctable] only if the corrector edits something.
        // statement_of: the statement the modifier stands in with its one-line wrappers.
        let mut statement = (loc.start_offset(), loc.end_offset());
        let mut parent = parent;
        while let Some(p) = parent.as_ref().filter(|p| wraps_on_the_same_line(src, anc, p)) {
            let i = p.index;
            statement = helpers::node_types::range(&anc[i]);
            parent = parent_of(anc, i);
        }
        let strict = block_style.as_deref() == Some("no_empty_lines") && inside_block(anc, parent.as_ref());
        // `children.first != statement` compares structurally: an identical modifier counts too.
        // A block's children end with its body.
        let same = |r: Option<&(usize, usize)>| r.is_some_and(|&r| helpers::node_equality::same(src, r, statement));
        let begin = parent.as_ref().filter(|p| p.shape == Shape::Begin);
        let insert_before = !previous_line_empty && (!strict || begin.is_none_or(|p| !same(p.children.first())));
        let insert_after = !strict || begin.is_some_and(|p| !same(p.children.last()));
        let line = helpers::whole_lines::range_by_whole_lines(src.text, loc.start_offset(), loc.end_offset(), false);
        // next_empty_line_range: source_range(buffer, last_line + 1, 0), one character.
        let next = if last_line < src.line_count() { src.line_start(last_line + 1) } else { src.text.len() };
        let next = (next, next + src.text[next..].chars().next().map_or(0, char::len_utf8));
        let around = style == "around";
        cx.add_fix(loc.start_offset(), loc.end_offset(), msg, |c| {
            if insert_before {
                c.insert_before(line.0, line.1, "\n");
            }
            if insert_after && around && !next_line_empty {
                c.insert_after(line.0, line.1, "\n");
            }
            if insert_after && !around && removable {
                c.remove(next.0, next.1);
            }
        });
    }
}
