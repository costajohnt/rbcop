use crate::prelude::*;
use std::collections::HashMap;

pub const NAME: &str = "Style/ProcCaseWhen";
pub static COP: ProcCaseWhen = ProcCaseWhen;
pub struct ProcCaseWhen;

const MSG: &str = "Avoid a `case`/`when` where every `when` is a proc or value literal: each proc literal allocates a new `Proc` every time the `case` is evaluated and adds `Proc#call` overhead, and the whole thing is just a harder-to-read `if`/`elsif` tree. Use `if`/`elsif` instead.";

/// `kind_of`: what a `when` condition, or the value of a constant, is.
#[derive(Clone, PartialEq)]
enum Kind {
    Proc,
    Value,
    Other,
    /// A constant, by its last name: the kind of the value assigned to that name in the file.
    Const(String),
}

/// `@constant_kinds`, which the cop collects from the whole file before it looks at any `case`,
/// and the `case`s, which are therefore judged after the walk.
#[derive(Default)]
struct Seen {
    constants: HashMap<String, Kind>,
    cases: Vec<((usize, usize), Vec<Kind>)>,
}

impl Cop for ProcCaseWhen {
    fn kinds(&self) -> &'static [usize] {
        &[kind::CONSTANT_WRITE_NODE, kind::CONSTANT_PATH_WRITE_NODE, kind::CASE_NODE]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        if let Some(case) = node.as_case_node() {
            if case.predicate().is_none() {
                return;
            }
            let mut kinds = Vec::new();
            for when in case.conditions().iter().filter_map(|w| w.as_when_node()) {
                kinds.extend(when.conditions().iter().map(|c| kind_of(&c)));
            }
            let range = (node.location().start_offset(), node.location().end_offset());
            cx.state::<Seen>().cases.push((range, kinds));
            return;
        }
        // `casgn` with a value: not the target of `A ||= 1` or of a multiple assignment.
        let (name, value) = if let Some(w) = node.as_constant_write_node() {
            (w.name().as_slice(), w.value())
        } else {
            let w = node.as_constant_path_write_node().unwrap();
            let Some(name) = w.target().name() else { return };
            (name.as_slice(), w.value())
        };
        // A constant assigned another constant is `:other`: the table is empty while it is built.
        let kind = match kind_of(&value) {
            Kind::Const(_) => Kind::Other,
            kind => kind,
        };
        // Whatever the namespace, and the last assignment in the file wins.
        cx.state::<Seen>().constants.insert(String::from_utf8_lossy(name).into_owned(), kind);
    }

    fn on_file(&self, cx: &mut Cx) {
        let seen = std::mem::take(cx.state::<Seen>());
        for (range, kinds) in seen.cases {
            let kinds: Vec<&Kind> = kinds
                .iter()
                .map(|k| match k {
                    Kind::Const(name) => seen.constants.get(name).unwrap_or(&Kind::Other),
                    kind => kind,
                })
                .collect();
            if kinds.contains(&&Kind::Proc) && kinds.iter().all(|k| matches!(k, Kind::Proc | Kind::Value)) {
                cx.add(range.0, range.1, MSG);
            }
        }
    }
}

fn kind_of(node: &Node) -> Kind {
    // `.freeze` on a receiver, as a parser `send`: without safe navigation or a literal block.
    let frozen = node
        .as_call_node()
        .filter(|c| method_name(c) == "freeze" && !c.is_safe_navigation() && literal_block(c).is_none())
        .and_then(|c| c.receiver());
    let node = frozen.as_ref().unwrap_or(node);
    if is_proc_literal(node) {
        Kind::Proc
    } else if helpers::literal_node::basic_literal(node) {
        Kind::Value
    } else if let Some(c) = node.as_constant_read_node() {
        Kind::Const(String::from_utf8_lossy(c.name().as_slice()).into_owned())
    } else if let Some(name) = node.as_constant_path_node().and_then(|c| c.name()) {
        Kind::Const(String::from_utf8_lossy(name.as_slice()).into_owned())
    } else {
        Kind::Other
    }
}

fn literal_block<'pr>(call: &ruby_prism::CallNode<'pr>) -> Option<ruby_prism::BlockNode<'pr>> {
    call.block().and_then(|b| b.as_block_node())
}

/// `proc_literal?`: `lambda { }`, `proc { }`, `Proc.new { }` and `::Proc.new { }`, as a `block` or
/// `numblock`, and `-> { }`, which is a block on a `lambda` send too. Not a block that uses `it`
/// (`itblock`).
fn is_proc_literal(node: &Node) -> bool {
    if let Some(lambda) = node.as_lambda_node() {
        return lambda.parameters().is_none_or(|p| p.as_it_parameters_node().is_none());
    }
    let Some(call) = node.as_call_node() else { return false };
    let Some(block) = literal_block(&call) else { return false };
    if block.parameters().is_some_and(|p| p.as_it_parameters_node().is_some())
        || call.is_safe_navigation()
        || call.arguments().is_some()
    {
        return false;
    }
    match call.receiver() {
        None => matches!(method_name(&call), "lambda" | "proc"),
        Some(r) => {
            let proc_const = r.as_constant_read_node().is_some_and(|c| c.name().as_slice() == b"Proc")
                || r.as_constant_path_node()
                    .is_some_and(|c| c.parent().is_none() && c.name().is_some_and(|n| n.as_slice() == b"Proc"));
            proc_const && method_name(&call) == "new"
        }
    }
}
