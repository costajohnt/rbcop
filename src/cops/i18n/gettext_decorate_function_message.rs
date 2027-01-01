use crate::helpers::i18n::{GETTEXT_DECORATORS, is_str, selector};
use crate::helpers::literal_node::folded_numeric;
use crate::helpers::node_types::{literal_block, range};
use crate::prelude::*;
use ruby_prism::{NodeList, Visit};

pub const NAME: &str = "I18n/GetText/DecorateFunctionMessage";
pub static COP: DecorateFunctionMessage = DecorateFunctionMessage;
pub struct DecorateFunctionMessage;

/// What the cop looks for under a node.
#[derive(Default)]
struct Scan {
    /// `already_decorated?`: a call whose selector is a decorator.
    decorated: bool,
    /// `concatenation_offense?`: a call whose selector is `+` (unary too).
    plus: bool,
    /// `interpolation_offense?`: a `dstr`.
    dstr: bool,
}

impl Scan {
    fn of(nodes: &[Node]) -> Scan {
        let mut scan = Scan::default();
        nodes.iter().for_each(|n| scan.visit(n));
        scan
    }

    fn selector(&mut self, s: &str) {
        self.decorated |= GETTEXT_DECORATORS.contains(&s);
        self.plus |= s == "+";
    }

    /// The parts of an `xstr`, `dsym` or `regexp`: its own text is `str` children, never a `dstr`.
    fn parts(&mut self, parts: NodeList) {
        parts.iter().filter(|p| p.as_string_node().is_none()).for_each(|p| self.visit(&p));
    }
}

impl<'pr> Visit<'pr> for Scan {
    fn visit_branch_node_enter(&mut self, node: Node<'pr>) {
        if let Some(c) = node.as_call_node() {
            // `+ 1` below 3.3 is parser's `(int 1)`.
            if !is_match_with_lvasgn(&c)
                && folded_numeric(&node).is_none()
                && let Some(s) = selector(&c)
            {
                self.selector(s);
            }
        } else if let Some(s) = written_call(&node).and_then(|w| w.selector) {
            self.selector(text(&s));
        }
        self.dstr |= node.as_interpolated_string_node().is_some() && !is_str(&node);
    }
    fn visit_leaf_node_enter(&mut self, node: Node<'pr>) {
        self.dstr |= is_parser_dstr(&node);
    }
    fn visit_interpolated_x_string_node(&mut self, node: &ruby_prism::InterpolatedXStringNode<'pr>) {
        self.parts(node.parts());
    }
    fn visit_interpolated_symbol_node(&mut self, node: &ruby_prism::InterpolatedSymbolNode<'pr>) {
        self.parts(node.parts());
    }
    fn visit_interpolated_regular_expression_node(&mut self, node: &ruby_prism::InterpolatedRegularExpressionNode<'pr>) {
        self.parts(node.parts());
    }
    fn visit_interpolated_match_last_line_node(&mut self, node: &ruby_prism::InterpolatedMatchLastLineNode<'pr>) {
        self.parts(node.parts());
    }
}

/// `node.inspect.include?(':str') || node.inspect.include?(':dstr')`: a string under the node, but
/// also a name that starts so (`foo.strip`, a local `str`). `to_s` prints a type as `(str`.
fn inspect_mentions_str(cx: &Cx, node: &Node) -> bool {
    let s = helpers::parser_sexp::sexp(node, cx.src).unwrap_or_default();
    [":str", ":dstr", "(str ", "(dstr"].iter().any(|n| s.contains(n))
}

/// Node#multiline?; a block's is about its delimiters.
fn is_multiline(cx: &Cx, node: &Node) -> bool {
    let (start, end) = match (node.as_lambda_node(), literal_block(node)) {
        (Some(l), _) => (l.opening_loc().start_offset(), l.closing_loc().start_offset()),
        (_, Some(b)) => (b.opening_loc().start_offset(), b.closing_loc().start_offset()),
        _ => range(node),
    };
    cx.src.line_of(start) != cx.src.line_of(end)
}

impl Cop for DecorateFunctionMessage {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE]
    }

    /// The selector is `raise` or `fail`, also in a setter call.
    fn restrict_on_send(&self) -> &'static [&'static str] {
        &["raise", "fail", "raise=", "fail="]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let call = node.as_call_node().unwrap();
        if is_csend(&call) {
            return;
        }
        let args = send_args(&call);
        let Some(first) = args.first() else { return };
        if Scan::of(&args).decorated || call.receiver().is_some_and(|r| Scan::of(&[r]).decorated) {
            return;
        }
        // string_constant?: a constant and something after it
        let constant = matches!(first, Node::ConstantReadNode { .. } | Node::ConstantPathNode { .. });
        let section = match args.get(1).filter(|_| constant) {
            Some(second) => second,
            None if inspect_mentions_str(cx, first) => first,
            None => return,
        };
        let simple = is_str(section);
        let scan = Scan::of(std::slice::from_ref(section));
        let problems = [
            (simple, "message string should be decorated. "),
            (is_multiline(cx, section), "message should not be a multi-line string. "),
            (scan.plus, "message should not be a concatenated string. "),
            (scan.dstr, "message should use correctly formatted interpolation. "),
        ];
        // The parts are joined with a backslash and an `n`: the gem quotes '\n' singly.
        let mut message = format!("'{}' function, ", method_name(&call));
        for (_, text) in problems.iter().filter(|(on, _)| *on) {
            message.push_str("\\n");
            message.push_str(text);
        }
        if !problems.iter().any(|(on, _)| *on) {
            message.push_str("\\nmessage should be decorated. ");
        }
        let (start, end) = range(section);
        cx.add_fix(start, end, message, |c| {
            if simple {
                c.wrap(start, end, "_(", ")");
            }
        });
    }
}
