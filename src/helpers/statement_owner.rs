//! Which parser-gem node a statement belongs to (`node.parent`, for a node that is a body).

use crate::prelude::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Owner {
    /// The program's only statement: no parent.
    Root,
    /// A parser `begin`; `delimited` in parentheses or an interpolation.
    Begin { delimited: bool },
    Kwbegin,
    /// The only statement protected by `rescue`, or of its `else`.
    Rescue,
    /// The only statement protected by `ensure`, or of the `ensure` itself.
    Ensure,
    /// The body of the `rescue` clause that starts here (not a modifier `rescue`).
    Resbody(usize),
    If,
    Ternary,
    /// The `else` of a `case`.
    CaseElse,
    When,
    In,
    /// `while` / `until`
    Loop,
    For,
    Block,
    Def,
    EndlessDef,
    /// `class`, `module` or `class <<`
    Class,
    Other,
}

/// The parser parent of a statement whose Prism ancestors are `ancestors`; None for a node that is
/// no statement (an operand, an argument, a condition, a modifier `rescue`'s side, ...). A call with
/// a literal block is the block here: its `send` is never a statement.
pub fn owner(ancestors: &[Node]) -> Option<Owner> {
    let (last, above) = ancestors.split_last()?;
    let many = last.as_statements_node()?.body().len() > 1;
    let (parent, above) = above.split_last()?;
    let conditional = |n: &Node| if helpers::parser_parent::is_ternary(n) { Owner::Ternary } else { Owner::If };
    let begin = |b: ruby_prism::BeginNode| {
        if b.rescue_clause().is_some() {
            Owner::Rescue
        } else if b.ensure_clause().is_some() {
            Owner::Ensure
        } else {
            Owner::Kwbegin
        }
    };
    Some(match parent {
        Node::ParenthesesNode { .. } | Node::EmbeddedStatementsNode { .. } => Owner::Begin { delimited: true },
        Node::BeginNode { .. } if !many || begin(parent.as_begin_node()?) == Owner::Kwbegin => begin(parent.as_begin_node()?),
        _ if many => Owner::Begin { delimited: false },
        Node::ProgramNode { .. } => Owner::Root,
        Node::EnsureNode { .. } => Owner::Ensure,
        Node::RescueNode { .. } => Owner::Resbody(parent.location().start_offset()),
        Node::ElseNode { .. } => match above.last()? {
            Node::CaseNode { .. } | Node::CaseMatchNode { .. } => Owner::CaseElse,
            Node::BeginNode { .. } => Owner::Rescue,
            n => conditional(n),
        },
        Node::IfNode { .. } | Node::UnlessNode { .. } => conditional(parent),
        Node::WhenNode { .. } => Owner::When,
        Node::InNode { .. } => Owner::In,
        Node::WhileNode { .. } | Node::UntilNode { .. } => Owner::Loop,
        Node::ForNode { .. } => Owner::For,
        Node::BlockNode { .. } | Node::LambdaNode { .. } => Owner::Block,
        Node::DefNode { .. } if parent.as_def_node()?.equal_loc().is_some() => Owner::EndlessDef,
        Node::DefNode { .. } => Owner::Def,
        Node::ClassNode { .. } | Node::ModuleNode { .. } | Node::SingletonClassNode { .. } => Owner::Class,
        _ => Owner::Other,
    })
}
