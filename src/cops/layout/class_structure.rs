use crate::prelude::*;
use helpers::select_by::plain_send;
use crate::source::Source;
use ruby_prism::CallNode;
use std::collections::{HashMap, HashSet};

pub const NAME: &str = "Layout/ClassStructure";
pub static COP: ClassStructure = ClassStructure;
pub struct ClassStructure;

const VISIBILITY_SCOPES: [&str; 3] = ["private", "protected", "public"];

struct Conf {
    order: Order,
    categories: Vec<(String, Vec<String>)>,
}

/// `cop_config['ExpectedOrder']`, read bare: on a String, `index`/`include?` find substrings
/// (character offsets) and `expected_order[i]` is one character.
enum Order {
    List(Vec<String>),
    Str(String),
}

impl Conf {
    fn index(&self, c: &str) -> Option<usize> {
        match &self.order {
            Order::List(order) => order.iter().position(|o| o == c),
            Order::Str(s) => s.find(c).map(|b| s[..b].chars().count()),
        }
    }

    /// `expected_order[i]`
    fn at(&self, i: usize) -> String {
        match &self.order {
            Order::List(order) => order[i].clone(),
            Order::Str(s) => s.chars().nth(i).map(String::from).unwrap_or_default(),
        }
    }

    fn find_category(&self, name: &str) -> Option<&str> {
        self.categories.iter().find(|(_, names)| names.iter().any(|n| n == name)).map(|(c, _)| c.as_str())
    }
}

/// The scope name of a receiver-less `private`/`protected`/`public` send.
fn visibility_scope(call: &CallNode) -> Option<&'static str> {
    let name = method_name(call);
    VISIBILITY_SCOPES.into_iter().find(|v| *v == name).filter(|_| call.receiver().is_none())
}

/// `(send nil? VISIBILITY_SCOPES)`.
fn visibility_block(node: &Node) -> Option<&'static str> {
    plain_send(node).filter(|c| send_args(c).is_empty()).and_then(|c| visibility_scope(&c))
}

/// The symbol arguments of a send: what `<(sym %method_name) ...>` can match.
fn sym_args(call: &CallNode) -> Vec<Vec<u8>> {
    send_args(call).iter().filter_map(|a| a.as_symbol_node().map(|s| s.unescaped().to_vec())).collect()
}

/// `(send nil? VISIBILITY_SCOPES <(sym _) ...>)`: the scope and the symbols (1.92: a modifier
/// applies to every symbol it is given).
fn visibility_inline_on_method_name(node: &Node) -> Option<(&'static str, Vec<Vec<u8>>)> {
    let call = plain_send(node)?;
    Some((visibility_scope(&call)?, sym_args(&call)))
}

/// class_method_visibility_modifier?: `(send nil? {:private_class_method :public_class_method}
/// <(sym _) ...>)`, as the category it gives (`private_class_methods`) and the symbols.
fn class_method_visibility_modifier(node: &Node) -> Option<(&'static str, Vec<Vec<u8>>)> {
    let call = plain_send(node).filter(|c| c.receiver().is_none())?;
    let category = match method_name(&call) {
        "private_class_method" => "private_class_methods",
        "public_class_method" => "public_class_methods",
        _ => return None,
    };
    Some((category, sym_args(&call)))
}

/// MethodDispatchNode#def_modifier?
fn def_modifier(call: &CallNode) -> bool {
    if call.receiver().is_some() {
        return false;
    }
    match send_args(call).into_iter().next() {
        Some(Node::DefNode { .. }) => true,
        Some(arg) => plain_send(&arg).is_some_and(|c| def_modifier(&c)),
        None => false,
    }
}

fn is_kwbegin(node: &Node) -> bool {
    node.as_begin_node().is_some_and(|b| b.begin_keyword_loc().is_some())
}

fn is_casgn(node: &Node) -> bool {
    matches!(node, Node::ConstantWriteNode { .. } | Node::ConstantPathWriteNode { .. })
}

/// A namespace-less `casgn` whose value is a send other than `<literal>.freeze`.
fn dynamic_constant(node: &Node) -> bool {
    let Some(casgn) = node.as_constant_write_node() else { return false };
    plain_send(&casgn.value()).is_some_and(|c| {
        !(method_name(&c) == "freeze"
            && c.receiver().is_some_and(|r| helpers::literal_node::recursive_basic_literal(&r)))
    })
}

/// One parser sibling list (a class body `begin`, a `kwbegin`, or a lone body statement) with the
/// per-element facts the cop needs, computed once so the work stays linear in the body size.
struct Body<'pr> {
    sibs: Vec<Node<'pr>>,
    class: Vec<String>,
    /// `expected_order` index, None when `ignore?`.
    rank: Vec<Option<usize>>,
    dynamic: Vec<bool>,
    dependent: Vec<bool>,
    /// Index of the last dynamic constant / bare visibility send before each element.
    last_dynamic: Vec<Option<usize>>,
    last_vblock: Vec<Option<usize>>,
    anchors: HashMap<(usize, usize), Option<usize>>,
}

impl<'pr> Body<'pr> {
    fn new(conf: &Conf, sibs: Vec<Node<'pr>>) -> Self {
        let n = sibs.len();
        // node_visibility: an inline `private :name` among the right siblings (the last one wins),
        // else the last bare visibility send among the left siblings, else public.
        let mut vis = vec!["public"; n];
        let mut last_dynamic = vec![None; n];
        let mut last_vblock = vec![None; n];
        let (mut d, mut v, mut scope) = (None, None, "public");
        for i in 0..n {
            last_dynamic[i] = d;
            last_vblock[i] = v;
            vis[i] = scope;
            if dynamic_constant(&sibs[i]) {
                d = Some(i);
            }
            if let Some(s) = visibility_block(&sibs[i]) {
                v = Some(i);
                scope = s;
            }
        }
        // For a `defs`, `vis` is its class_method_category: the last `private_class_method :name`
        // (or `public_`) among the right siblings, else `public_class_methods`.
        let mut inline: HashMap<Vec<u8>, &'static str> = HashMap::new();
        let mut class_inline: HashMap<Vec<u8>, &'static str> = HashMap::new();
        for i in (0..n).rev() {
            if let Some(def) = sibs[i].as_def_node() {
                let singleton = def.receiver().is_some();
                match (if singleton { &class_inline } else { &inline }).get(def.name().as_slice()) {
                    Some(s) => vis[i] = s,
                    None if singleton => vis[i] = "public_class_methods",
                    None => {}
                }
            }
            if let Some((s, names)) = visibility_inline_on_method_name(&sibs[i]) {
                for name in names {
                    inline.entry(name).or_insert(s);
                }
            }
            if let Some((s, names)) = class_method_visibility_modifier(&sibs[i]) {
                for name in names {
                    class_inline.entry(name).or_insert(s);
                }
            }
        }
        // private_constant?: `parent.each_child_node(:send)` with a matching symbol argument.
        let private: HashSet<Vec<u8>> = sibs
            .iter()
            .filter_map(plain_send)
            .filter(|c| method_name(c) == "private_constant")
            .flat_map(|c| send_args(&c).into_iter().filter_map(|a| a.as_symbol_node().map(|s| s.unescaped().to_vec())))
            .collect();
        let class: Vec<String> = (0..n).map(|i| classify(conf, &sibs[i], vis[i])).collect();
        let rank = (0..n)
            .map(|i| {
                let c = &class[i];
                let private_const =
                    sibs[i].as_constant_write_node().is_some_and(|w| private.contains(w.name().as_slice()));
                if c.ends_with('=') || private_const { None } else { conf.index(c) }
            })
            .collect();
        let dynamic = sibs.iter().map(dynamic_constant).collect();
        let dependent = sibs.iter().map(|s| visibility_dependent(conf, s)).collect();
        Body { sibs, class, rank, dynamic, dependent, last_dynamic, last_vblock, anchors: HashMap::new() }
    }

    /// insertion_anchor: the first left sibling after the last barrier whose category is expected
    /// after the node's. Memoised per (span start, rank): a span start is shared by every element
    /// up to the next barrier, so the scans stay linear per rank.
    fn insertion_anchor(&mut self, i: usize) -> Option<usize> {
        let index = self.rank[i]?;
        let barrier = if self.dependent[i] { self.last_dynamic[i].max(self.last_vblock[i]) } else { self.last_dynamic[i] };
        let from = barrier.map_or(0, |b| b + 1);
        let rank = &self.rank;
        let first = *self
            .anchors
            .entry((from, index))
            .or_insert_with(|| (from..rank.len()).find(|&j| rank[j].is_some_and(|x| x > index)));
        first.filter(|&j| j < i)
    }

    /// movable_group: the node and the contiguous same-category movable right siblings.
    fn movable_group(&self, i: usize) -> Vec<usize> {
        let mut group = vec![i];
        for j in i + 1..self.sibs.len() {
            if self.class[j] != self.class[i] || self.rank[j].is_none() || self.dynamic[j] {
                break;
            }
            group.push(j);
        }
        group
    }
}

/// classify (`vis` is the element's node_visibility).
fn classify(conf: &Conf, node: &Node, vis: &str) -> String {
    if let Some(call) = node.as_call_node() {
        if let Some(Node::BlockNode { .. }) = call.block() {
            let block = call.block().unwrap().as_block_node().unwrap();
            return match block.parameters() {
                Some(Node::NumberedParametersNode { .. }) => "numblock".into(),
                Some(Node::ItParametersNode { .. }) => "itblock".into(),
                _ if is_csend(&call) => "csend".into(),
                // classify(node.send_node): the send has no siblings inside the block.
                _ => send_category(conf, &call, "public"),
            };
        }
        if !is_csend(&call) {
            return send_category(conf, &call, vis);
        }
    }
    let name: String = match node {
        Node::DefNode { .. } => {
            let def = node.as_def_node().unwrap();
            if def.receiver().is_some() {
                vis.into()
            } else if def.name().as_slice() == b"initialize" {
                "initializer".into()
            } else {
                format!("{vis}_methods")
            }
        }
        _ if is_casgn(node) => "constants".into(),
        Node::SingletonClassNode { .. } => "class_singleton".into(),
        Node::CallNode { .. } => "csend".into(),
        _ if is_kwbegin(node) => "kwbegin".into(),
        // ponytail: other node types only matter if a category is named after them.
        _ => helpers::literal_node::parser_type(node).into(),
    };
    conf.find_category(&name).map_or(name, str::to_string)
}

/// find_send_node_category.
fn send_category(conf: &Conf, call: &CallNode, vis: &str) -> String {
    let name = method_name(call);
    let key = conf.find_category(name).unwrap_or(name);
    let visibility_key = if def_modifier(call) {
        if name.ends_with("_class_method") { format!("{name}s") } else { format!("{name}_methods") }
    } else {
        format!("{vis}_{key}")
    };
    if conf.index(&visibility_key).is_some() { visibility_key } else { key.to_string() }
}

/// visibility_dependent?
fn visibility_dependent(conf: &Conf, node: &Node) -> bool {
    if node.as_def_node().is_some_and(|d| d.receiver().is_none()) {
        return true;
    }
    let Some(call) = plain_send(node) else { return false };
    if def_modifier(&call) {
        return false;
    }
    let name = method_name(&call);
    let key = conf.find_category(name).unwrap_or(name);
    VISIBILITY_SCOPES.iter().any(|v| conf.index(&format!("{v}_{key}")).is_some())
}

/// class_elements + flatten_class_elements: sibling lists and the elements `(body, index)` in order.
fn flatten<'pr>(conf: &Conf, list: Vec<Node<'pr>>, bodies: &mut Vec<Body<'pr>>, elems: &mut Vec<(usize, usize)>) {
    let mut nested: Vec<Option<Vec<Node<'pr>>>> = list
        .iter()
        .map(|node| {
            let b = node.as_begin_node().filter(|b| b.begin_keyword_loc().is_some())?;
            // A kwbegin with rescue/ensure has one child of an ignored type.
            if b.rescue_clause().is_some() || b.ensure_clause().is_some() {
                return Some(Vec::new());
            }
            Some(b.statements().map(|s| s.body().iter().collect()).unwrap_or_default())
        })
        .collect();
    let bi = bodies.len();
    bodies.push(Body::new(conf, list));
    for (i, kw) in nested.iter_mut().enumerate() {
        match kw.take() {
            Some(children) => flatten(conf, children, bodies, elems),
            None => elems.push((bi, i)),
        }
    }
}

/// `processed_source.comment_at_line(line)` exists.
fn comment_starts_on(src: &Source, line: usize) -> bool {
    let start = src.line_start(line);
    let i = src.comments.partition_point(|c| c.start < start);
    src.comments.get(i).is_some_and(|c| src.line_of(c.start) == line)
}

/// The first line of a node with its comment (`begin_pos_with_comment`), and the last line of the
/// node or its heredocs (`end_position_for`).
fn lines_with_comment(src: &Source, node: &Node) -> (usize, usize) {
    let loc = node.location();
    let first_line = src.line_of(loc.start_offset());
    let mut start_line = first_line;
    for line in (1..first_line).rev() {
        if !comment_starts_on(src, line) {
            break;
        }
        if whole_line_comment(src, line) {
            start_line = line;
        }
    }
    let mut line = src.line_of(loc.end_offset());
    if let Some((heredoc_end, _)) = helpers::heredoc::last_heredoc_end(node) {
        line = line.max(src.line_of(heredoc_end));
    }
    (start_line, line)
}

/// whole_line_comment_at_line?
fn whole_line_comment(src: &Source, line: usize) -> bool {
    line_text(src, line).trim_start_matches(helpers::ruby_string::is_space).starts_with('#')
}

/// `buffer.source_line(line)` for a line in the buffer.
fn line_text<'a>(src: &Source<'a>, line: usize) -> &'a str {
    src.lines.get(line - 1).copied().unwrap_or("")
}

/// The end of `line`, before its line break.
fn line_end(src: &Source, line: usize) -> usize {
    if line < src.line_count() { src.line_start(line + 1) - 1 } else { src.text.len() }
}

/// source_range_with_comment with ClassStructure's begin/end positions; None where RuboCop's range
/// would start before the buffer (an element on line 1), which raises.
fn range_with_comment(src: &Source, node: &Node) -> Option<(usize, usize)> {
    let (first, last) = lines_with_comment(src, node);
    Some((src.line_start(first).checked_sub(1)?, line_end(src, last)))
}

/// An offense's correction: the insertion anchor and moved_group, as indexes into its Body.
type Move = Option<(usize, Vec<usize>)>;

/// collapsing_nodes: the moved elements whose removal takes the blank lines above them, as
/// structural keys (a Ruby Set of nodes). `moves` holds each offense's body and correction. None
/// where RuboCop raises.
fn collapsing_nodes(cx: &Cx, bodies: &[Body], moves: &[(usize, usize, Move)]) -> Option<HashSet<Vec<String>>> {
    let src = cx.src;
    let node = |(b, i): (usize, usize)| &bodies[b].sibs[i];
    let key = |at: (usize, usize)| {
        let loc = node(at).location();
        helpers::node_equality::hash_shape(src, loc.start_offset(), loc.end_offset())
    };
    let mut keys = HashSet::new();
    let mut moved = Vec::new();
    let mut anchors = Vec::new();
    for (b, i, mv) in moves {
        let loc = node((*b, *i)).location();
        if let Some((anchor, group)) = mv
            && cx.block_runs(loc.start_offset(), loc.end_offset())
        {
            moved.extend(group.iter().map(|&j| (*b, j)).filter(|&at| keys.insert(key(at))));
            anchors.push((*b, *anchor));
        }
    }
    // moved_runs: siblings with only blank lines between them.
    moved.sort_by_key(|&at| node(at).location().start_offset());
    let blank = |line: usize| helpers::ruby_string::blank(line_text(src, line));
    let runs = moved.chunk_by(|&a, &b| {
        let between = lines_with_comment(src, node(a)).1 + 1..lines_with_comment(src, node(b)).0;
        a.0 == b.0 && a.1 + 1 == b.1 && between.into_iter().all(blank)
    });
    // separators: the first element with a blank line above it, in each run that a remaining
    // element or a comment directly follows.
    for run in runs {
        let &(b, i) = run.last()?;
        let next = lines_with_comment(src, node((b, i))).1 + 1;
        if next > src.line_count() {
            return None;
        }
        if blank(next) || !(i + 1 < bodies[b].sibs.len() || whole_line_comment(src, next)) {
            continue;
        }
        for &at in run {
            let above = lines_with_comment(src, node(at)).0.checked_sub(1).filter(|&l| l > 0)?;
            if blank(above) {
                anchors.push(at);
                break;
            }
        }
    }
    for at in anchors {
        keys.remove(&key(at));
    }
    Some(keys)
}

impl Cop for ClassStructure {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::CLASS_NODE, kind::SINGLETON_CLASS_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let body = match node {
            Node::ClassNode { .. } => node.as_class_node().unwrap().body(),
            _ => node.as_singleton_class_node().unwrap().body(),
        };
        // A body with rescue/ensure is one (ignored) element.
        let Some(stmts) = body.as_ref().and_then(Node::as_statements_node) else { return };
        let conf = Conf {
            order: match cx.cfg.get("ExpectedOrder") {
                Some(Value::Str(s)) => Order::Str(s.clone()),
                _ => Order::List(cx.cfg.array_bare("ExpectedOrder")),
            },
            // ponytail: category members as an Array (the documented form).
            categories: match cx.cfg.get("Categories") {
                Some(Value::Map(m)) => m
                    .0
                    .iter()
                    .map(|(k, v)| {
                        let names = match v {
                            Value::Seq(items) => items.iter().filter_map(Value::as_string).collect(),
                            _ => Vec::new(),
                        };
                        (k.clone(), names)
                    })
                    .collect(),
                _ => Vec::new(),
            },
        };
        let mut bodies = Vec::new();
        let mut elems = Vec::new();
        flatten(&conf, stmts.body().iter().collect(), &mut bodies, &mut elems);

        // out_of_order_elements
        let mut out = Vec::new();
        let mut max_index: Option<usize> = None;
        let mut previous: Option<&str> = None;
        for &(bi, i) in &elems {
            let b = &bodies[bi];
            let Some(index) = b.rank[i] else { continue };
            let category = b.class[i].as_str();
            if let Some(max) = max_index
                && index < max
                && previous != Some(category)
            {
                out.push((bi, i, format!("`{category}` is supposed to appear before `{}`.", conf.at(max))));
            }
            max_index = max_index.max(Some(index));
            previous = Some(category);
        }

        if out.is_empty() {
            return;
        }
        let src = cx.src;
        let moves: Vec<(usize, usize, Move)> = out
            .iter()
            .map(|&(bi, i, _)| {
                let body = &mut bodies[bi];
                let anchor = if body.dynamic[i] { None } else { body.insertion_anchor(i) };
                (bi, i, anchor.map(|a| (a, body.movable_group(i))))
            })
            .collect();
        let Some(collapsing) = collapsing_nodes(cx, &bodies, &moves) else { return };
        // Registered in reverse source order, like RuboCop.
        for ((bi, i, msg), (_, _, mv)) in out.into_iter().zip(moves).rev() {
            let body = &bodies[bi];
            // (anchor, the element with its comment, the removed range)
            let mut edits: Vec<(helpers::heredoc::Span, helpers::heredoc::Span, helpers::heredoc::Span)> = Vec::new();
            if let Some((anchor, group)) = mv {
                // A range starting before the buffer raises in the corrector: RuboCop's on_class
                // stops there, losing this offense and the earlier ones.
                let Some(anchor_range) = range_with_comment(src, &body.sibs[anchor]) else { return };
                for j in group.into_iter().rev() {
                    let Some(r) = range_with_comment(src, &body.sibs[j]) else { return };
                    // vacated_range
                    let l = body.sibs[j].location();
                    let shape = || helpers::node_equality::hash_shape(src, l.start_offset(), l.end_offset());
                    let mut vacated = r;
                    if !collapsing.is_empty() && collapsing.contains(&shape()) {
                        let above = (1..=src.line_of(r.0)).rev().find(|&l| !helpers::ruby_string::blank(line_text(src, l)));
                        vacated.0 = above.map_or(r.0, |l| line_end(src, l));
                    }
                    edits.push((anchor_range, r, vacated));
                }
            }
            let loc = body.sibs[i].location();
            cx.add_fix(loc.start_offset(), loc.end_offset(), msg, |c| {
                for (anchor, r, vacated) in edits {
                    c.insert_before(anchor.0, anchor.1, &src.text[r.0..r.1]);
                    c.remove(vacated.0, vacated.1);
                }
            });
        }
    }
}
