use crate::helpers::graphql::{field_name, kwarg, kwargs, resolver_method_option, sym_value};
use crate::helpers::thread_safety::each_node;
use crate::prelude::*;
use crate::source::Source;

pub const NAME: &str = "GraphQL/UnnecessaryFieldAlias";
pub static COP: UnnecessaryFieldAlias = UnnecessaryFieldAlias;
pub struct UnnecessaryFieldAlias;

/// `processed_source.comment_at_line(line)`: the comment starting on `line`.
fn comment_at_line(src: &Source, line: usize) -> Option<(usize, usize)> {
    src.comments.iter().find(|c| src.line_of(c.start) == line).map(|c| (c.start, c.end))
}

/// `buffer.line_range(node.last_line).end_pos`
fn end_of_line(src: &Source, end: usize) -> usize {
    let line = src.line_of(end);
    src.text[src.line_start(line)..].find('\n').map_or(src.text.len(), |i| src.line_start(line) + i)
}

/// The corrector's edit: `(start, end, replacement)`.
fn remove_pair(src: &Source, elems: &[(usize, usize)], idx: usize, previous_arg: Option<(usize, usize)>) -> Option<(usize, usize, String)> {
    let (ps, pe) = elems[idx];
    let next = elems.get(idx + 1);
    // `pair.left_sibling || pair.parent.left_sibling`
    let previous = if idx > 0 { Some(elems[idx - 1]) } else { previous_arg };
    if let Some(&(ns, _)) = next {
        return Some((ps, ns, String::new()));
    }
    let (_, prev_end) = previous?;
    // comment_before_last_pair, comma_before
    let comment = comment_at_line(src, src.line_of(prev_end)).filter(|&(_, ce)| ce <= ps);
    if let Some((cs, ce)) = comment {
        let line_begin = src.line_start(src.line_of(cs));
        let before = src.text[line_begin..cs].trim_end_matches([' ', '\t', '\n', '\r', '\x0c', '\x0b']);
        if before.ends_with(',') {
            let comma = line_begin + before.len() - 1;
            let own = comment_at_line(src, src.line_of(pe));
            let eol = end_of_line(src, pe);
            let stop = own.map_or(eol, |(s, _)| s);
            let code_after = src.text[pe..stop].trim_end_matches(|c: char| c.is_ascii_whitespace() || c == '\0');
            return Some((comma, eol, format!("{code_after} {}", &src.text[cs..ce])));
        }
    }
    Some((prev_end, pe, String::new()))
}

impl Cop for UnnecessaryFieldAlias {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE]
    }

    fn restrict_on_send(&self) -> &'static [&'static str] {
        &["field"]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let call = node.as_call_node().unwrap();
        let t = cx.src.target_ruby;
        let Some(name) = field_name(&call, t) else { return };
        let sym_of = |key: &str| kwarg(&call, key, t).and_then(|p| sym_value(&p.value(), t));
        // Kwargs#alias: the first `alias:` pair whose value is a symbol.
        let alias = kwargs(&call).iter().filter_map(|n| n.as_assoc_node()).find_map(|p| {
            (sym_value(&p.key(), t).as_deref() == Some("alias")).then(|| sym_value(&p.value(), t)).flatten()
        });
        let kw = if alias.as_deref() == Some(&name) {
            "alias"
        } else if sym_of("method").as_deref() == Some(&name) {
            "method"
        } else if resolver_method_option(&call, t).as_deref() == Some(&name) {
            "resolver_method"
        } else if sym_of("hash_key").as_deref() == Some(&name) {
            "hash_key"
        } else {
            return;
        };
        let msg = format!("Unnecessary :{kw} configured");
        let (s, e) = send_range(&call);
        let heredoc = send_args(&call).iter().flat_map(|a| each_node(a)).any(|n| is_heredoc(&n));
        if heredoc {
            return cx.add_with(s, e, msg, false);
        }
        let elems: Vec<Node> = kwargs(&call);
        let ranges: Vec<(usize, usize)> = elems.iter().map(helpers::node_types::range).collect();
        // `node.last_argument.pairs.find { |pair| pair.key.value == kwarg.to_sym }`
        let Some(idx) = elems.iter().position(|n| {
            n.as_assoc_node().is_some_and(|p| {
                let k = p.key();
                sym_value(&k, t).as_deref() == Some(kw)
            })
        }) else {
            return cx.add_with(s, e, msg, false);
        };
        let args = call_args(&call);
        let previous_arg = (args.len() >= 2).then(|| helpers::node_types::range(&args[args.len() - 2]));
        // Without a previous argument the corrector raises (`nil.last_line`) and the offense is lost.
        let Some(edit) = remove_pair(cx.src, &ranges, idx, previous_arg) else { return };
        cx.add_fix(s, e, msg, |c| c.replace(edit.0, edit.1, &edit.2));
    }
}
