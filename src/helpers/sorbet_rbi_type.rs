//! The parts of the rbi gem (0.5.0) rubocop-sorbet's autocorrections use: `RBI::Type.parse_string`
//! (a Sorbet type expression to an RBI::Type), `Type#to_rbi`, `Type#rbs_string` (RBI's
//! TypePrinter) and `Type#simplify`; plus rubocop-sorbet's `RBSParser` lookups of the RBS
//! comments attached to a node (`rbs_annotation_after`, `rbs_signatures_before`).

use crate::helpers::rbs;
use crate::source::Source;
use ruby_prism::Node;

#[derive(Clone, Debug, PartialEq)]
pub enum Key {
    Sym(String),
    Str(String),
    /// Another literal (an RBS record's `1 => T`), which RBI prints as nothing.
    Other(String),
}

#[derive(Clone, Debug, PartialEq, Default)]
pub enum Type {
    Simple(String),
    Anything,
    AttachedClass,
    Boolean,
    NoReturn,
    SelfType,
    Untyped,
    #[default]
    Void,
    Class(Box<Type>),
    Module(Box<Type>),
    ClassOf(Box<Type>, Vec<Type>),
    Nilable(Box<Type>),
    All(Vec<Type>),
    Any(Vec<Type>),
    Generic(String, Vec<Type>),
    TypeParameter(String),
    TypeAlias(String, Box<Type>),
    Tuple(Vec<Type>),
    Shape(Vec<(Key, Type)>),
    Proc { params: Vec<(String, Type)>, returns: Box<Type>, bind: Option<Box<Type>> },
}

/// `RBI::Type::Error` (parse failures, rescued by the cops) or another RBI::Error / NameError
/// (not rescued: a cop error).
#[derive(Debug, PartialEq)]
pub enum Error {
    Type,
    Other,
}

fn slice<'a>(node: &Node<'a>) -> &'a str {
    crate::ast::node_text(node)
}

fn args<'pr>(call: &ruby_prism::CallNode<'pr>) -> Vec<Node<'pr>> {
    call.arguments().map(|a| a.arguments().iter().collect()).unwrap_or_default()
}

fn exactly<'pr>(call: &ruby_prism::CallNode<'pr>, n: usize) -> Result<Vec<Node<'pr>>, Error> {
    let a = args(call);
    if a.len() == n { Ok(a) } else { Err(Error::Type) }
}

fn at_least<'pr>(call: &ruby_prism::CallNode<'pr>, n: usize) -> Result<Vec<Node<'pr>>, Error> {
    let a = args(call);
    if a.len() >= n { Ok(a) } else { Err(Error::Type) }
}

/// `t?`: `T` or `::T`.
fn is_t(node: Option<&Node>) -> bool {
    match node {
        Some(Node::ConstantReadNode { .. }) => node.unwrap().as_constant_read_node().unwrap().name().as_slice() == b"T",
        Some(Node::ConstantPathNode { .. }) => {
            let p = node.unwrap().as_constant_path_node().unwrap();
            p.parent().is_none() && p.name().is_some_and(|n| n.as_slice() == b"T")
        }
        _ => false,
    }
}

fn path_named(node: &Node, name: &[u8]) -> bool {
    node.as_constant_path_node()
        .is_some_and(|p| is_t(p.parent().as_ref()) && p.name().is_some_and(|n| n.as_slice() == name))
}

fn call_name<'a>(call: &ruby_prism::CallNode<'a>) -> &'a [u8] {
    call.name().as_slice()
}

/// RBI::Type.parse_string.
pub fn parse_string(s: &str) -> Result<Type, Error> {
    let result = ruby_prism::parse(s.as_bytes());
    if result.errors().next().is_some() {
        return Err(Error::Type);
    }
    let program = result.node();
    let stmts: Vec<Node> = program.as_program_node().unwrap().statements().body().iter().collect();
    match stmts.as_slice() {
        [only] => parse_node(only),
        _ => Err(Error::Type),
    }
}

/// RBI::Type.parse_node.
pub fn parse_node(node: &Node) -> Result<Type, Error> {
    match node {
        Node::ConstantReadNode { .. } => Ok(Type::Simple(slice(node).to_string())),
        Node::ConstantPathNode { .. } => {
            Ok(if path_named(node, b"Boolean") { Type::Boolean } else { Type::Simple(slice(node).to_string()) })
        }
        Node::ConstantWriteNode { .. } | Node::ConstantPathWriteNode { .. } => {
            let (value, name) = match node.as_constant_write_node() {
                Some(w) => (w.value(), String::from_utf8_lossy(w.name().as_slice()).into_owned()),
                None => {
                    let w = node.as_constant_path_write_node().unwrap();
                    (w.value(), full_name(&w.target().as_node()))
                }
            };
            if let Some(c) = value.as_call_node()
                && is_t(c.receiver().as_ref())
                && call_name(&c) == b"type_alias"
                && let Some(b) = c.block().and_then(|b| b.as_block_node())
                && let Some(first) = b.body().and_then(|s| s.as_statements_node()).and_then(|s| s.body().iter().next())
            {
                return Ok(Type::TypeAlias(name, Box::new(parse_node(&first)?)));
            }
            Ok(Type::Simple(slice(node).to_string()))
        }
        Node::CallNode { .. } => parse_call(&node.as_call_node().unwrap()),
        Node::ArrayNode { .. } => Ok(Type::Tuple(
            node.as_array_node().unwrap().elements().iter().map(|e| parse_node(&e)).collect::<Result<_, _>>()?,
        )),
        Node::HashNode { .. } | Node::KeywordHashNode { .. } => {
            let elements: Vec<Node> = match node.as_hash_node() {
                Some(h) => h.elements().iter().collect(),
                None => node.as_keyword_hash_node().unwrap().elements().iter().collect(),
            };
            let mut shape: Vec<(Key, Type)> = Vec::new();
            for e in elements {
                let Some(a) = e.as_assoc_node() else { return Err(Error::Type) };
                let key = a.key();
                let key = if let Some(s) = key.as_symbol_node() {
                    Key::Sym(String::from_utf8_lossy(s.unescaped()).into_owned())
                } else if let Some(s) = key.as_string_node() {
                    Key::Str(String::from_utf8_lossy(s.unescaped()).into_owned())
                } else {
                    return Err(Error::Type);
                };
                let value = parse_node(&a.value())?;
                // `.to_h`: a repeated key keeps its first position and its last value.
                match shape.iter_mut().find(|(k, _)| *k == key) {
                    Some(slot) => slot.1 = value,
                    None => shape.push((key, value)),
                }
            }
            Ok(Type::Shape(shape))
        }
        Node::ParenthesesNode { .. } => {
            let body = node.as_parentheses_node().unwrap().body();
            let Some(s) = body.as_ref().and_then(|b| b.as_statements_node()) else { return Err(Error::Type) };
            let children: Vec<Node> = s.body().iter().collect();
            match children.as_slice() {
                [only] => parse_node(only),
                _ => Err(Error::Type),
            }
        }
        _ => Err(Error::Type),
    }
}

/// Prism ConstantPathNode#full_name (`::` prefix dropped).
fn full_name(node: &Node) -> String {
    slice(node).trim_start_matches("::").to_string()
}

fn parse_call(node: &ruby_prism::CallNode) -> Result<Type, Error> {
    let recv = node.receiver();
    match call_name(node) {
        b"void" => {
            exactly(node, 0)?;
            if recv.is_none() {
                return Ok(Type::Void);
            }
        }
        b"[]" => {
            match &recv {
                Some(r @ Node::ConstantReadNode { .. }) => {
                    let a = at_least(node, 1)?;
                    return Ok(Type::Generic(slice(r).to_string(), a.iter().map(parse_node).collect::<Result<_, _>>()?));
                }
                Some(r @ Node::ConstantPathNode { .. }) => {
                    if path_named(r, b"Class") {
                        let a = exactly(node, 1)?;
                        return Ok(Type::Class(Box::new(parse_node(&a[0])?)));
                    }
                    if path_named(r, b"Module") {
                        let a = exactly(node, 1)?;
                        return Ok(Type::Module(Box::new(parse_node(&a[0])?)));
                    }
                    let a = at_least(node, 1)?;
                    return Ok(Type::Generic(slice(r).to_string(), a.iter().map(parse_node).collect::<Result<_, _>>()?));
                }
                Some(Node::CallNode { .. }) => {
                    let r = recv.as_ref().unwrap().as_call_node().unwrap();
                    if is_t(r.receiver().as_ref()) && call_name(&r) == b"class_of" {
                        let ta = exactly(&r, 1)?;
                        let t = parse_node(&ta[0])?;
                        if !matches!(t, Type::Simple(_)) {
                            return Err(Error::Type);
                        }
                        let a = at_least(node, 1)?;
                        return Ok(Type::ClassOf(Box::new(t), a.iter().map(parse_node).collect::<Result<_, _>>()?));
                    }
                }
                _ => {}
            }
            return Err(Error::Type);
        }
        _ => {}
    }
    if is_t_proc(node) {
        return parse_proc(node);
    }
    if !is_t(recv.as_ref()) {
        return Err(Error::Type);
    }
    let one = |node| -> Result<Type, Error> { parse_node(&exactly(node, 1)?[0]) };
    Ok(match call_name(node) {
        b"nilable" => Type::Nilable(Box::new(one(node)?)),
        b"anything" => exactly(node, 0).map(|_| Type::Anything)?,
        b"untyped" => exactly(node, 0).map(|_| Type::Untyped)?,
        b"noreturn" => exactly(node, 0).map(|_| Type::NoReturn)?,
        b"self_type" => exactly(node, 0).map(|_| Type::SelfType)?,
        b"attached_class" => exactly(node, 0).map(|_| Type::AttachedClass)?,
        b"class_of" => {
            let t = one(node)?;
            if !matches!(t, Type::Simple(_)) {
                return Err(Error::Type);
            }
            Type::ClassOf(Box::new(t), Vec::new())
        }
        b"all" => Type::All(at_least(node, 2)?.iter().map(parse_node).collect::<Result<_, _>>()?),
        b"any" => Type::Any(at_least(node, 2)?.iter().map(parse_node).collect::<Result<_, _>>()?),
        b"type_parameter" => {
            let a = exactly(node, 1)?;
            if a[0].as_symbol_node().is_none() {
                return Err(Error::Type);
            }
            Type::TypeParameter(slice(&a[0]).trim_start_matches(':').to_string())
        }
        _ => return Err(Error::Type),
    })
}

/// `call_chain`: the receivers down to the first non-call, outermost last.
fn call_chain<'pr>(node: &ruby_prism::CallNode<'pr>) -> Vec<Node<'pr>> {
    let mut chain = vec![node.as_node()];
    let mut recv = node.receiver();
    while let Some(r) = recv {
        let next = r.as_call_node().and_then(|c| c.receiver());
        let is_call = r.as_call_node().is_some();
        chain.insert(0, r);
        if !is_call {
            break;
        }
        recv = next;
    }
    chain
}

fn is_t_proc(node: &ruby_prism::CallNode) -> bool {
    let chain = call_chain(node);
    chain.len() >= 2 && is_t(Some(&chain[0])) && chain[1].as_call_node().is_some_and(|c| call_name(&c) == b"proc")
}

fn parse_proc(node: &ruby_prism::CallNode) -> Result<Type, Error> {
    let mut calls = call_chain(node);
    calls.reverse();
    calls.pop();
    let (mut params, mut returns, mut bind) = (Vec::new(), Type::Void, None);
    for call in &calls {
        let Some(call) = call.as_call_node() else { return Err(Error::Type) };
        match call_name(&call) {
            b"params" => {
                let a = args(&call);
                let Some(hash) = a.first().and_then(|h| h.as_keyword_hash_node()) else { return Err(Error::Type) };
                let mut p: Vec<(String, Type)> = Vec::new();
                for e in hash.elements().iter() {
                    let Some(e) = e.as_assoc_node() else { return Err(Error::Type) };
                    let name = slice(&e.key()).trim_end_matches(':').to_string();
                    let t = parse_node(&e.value())?;
                    match p.iter_mut().find(|(k, _)| *k == name) {
                        Some(slot) => slot.1 = t,
                        None => p.push((name, t)),
                    }
                }
                params = p;
            }
            b"returns" => returns = parse_node(&exactly(&call, 1)?[0])?,
            b"void" => returns = Type::Void,
            b"proc" => break,
            b"bind" => bind = Some(Box::new(parse_node(&exactly(&call, 1)?[0])?)),
            _ => return Err(Error::Type),
        }
    }
    Ok(Type::Proc { params, returns: Box::new(returns), bind })
}

/// Ruby Symbol#inspect for a type parameter name.
fn symbol_inspect(name: &str) -> String {
    crate::helpers::ruby_string::symbol_inspect(name.as_bytes())
}

impl Type {
    /// Type#to_rbi.
    pub fn to_rbi(&self) -> String {
        let join = |ts: &[Type]| ts.iter().map(Type::to_rbi).collect::<Vec<_>>().join(", ");
        match self {
            Type::Simple(n) => n.clone(),
            Type::Anything => "::T.anything".into(),
            Type::AttachedClass => "::T.attached_class".into(),
            Type::Boolean => "::T::Boolean".into(),
            Type::NoReturn => "::T.noreturn".into(),
            Type::SelfType => "::T.self_type".into(),
            Type::Untyped => "::T.untyped".into(),
            Type::Void => "void".into(),
            Type::Class(t) => format!("::T::Class[{}]", t.to_rbi()),
            Type::Module(t) => format!("::T::Module[{}]", t.to_rbi()),
            Type::ClassOf(t, p) if p.is_empty() => format!("::T.class_of({})", t.to_rbi()),
            Type::ClassOf(t, p) => format!("::T.class_of({})[{}]", t.to_rbi(), join(p)),
            Type::Nilable(t) => format!("::T.nilable({})", t.to_rbi()),
            Type::All(ts) => format!("::T.all({})", join(ts)),
            Type::Any(ts) => format!("::T.any({})", join(ts)),
            Type::Generic(n, ts) => format!("{n}[{}]", join(ts)),
            Type::TypeParameter(n) => format!("::T.type_parameter({})", symbol_inspect(n)),
            Type::TypeAlias(n, t) => format!("{n} = ::T.type_alias {{ {} }}", t.to_rbi()),
            Type::Tuple(ts) => format!("[{}]", join(ts)),
            Type::Shape(fields) if fields.is_empty() => "{}".into(),
            Type::Shape(fields) => {
                let f: Vec<String> = fields
                    .iter()
                    .map(|(k, t)| match k {
                        Key::Sym(n) => format!("{n}: {}", t.to_rbi()),
                        Key::Str(n) => format!("{} => {}", crate::helpers::ruby_string::inspect(n.as_bytes()), t.to_rbi()),
                        Key::Other(_) => String::new(),
                    })
                    .collect();
                format!("{{ {} }}", f.join(", "))
            }
            Type::Proc { params, returns, bind } => {
                let mut s = String::from("::T.proc");
                if let Some(b) = bind {
                    s.push_str(&format!(".bind({})", b.to_rbi()));
                }
                if !params.is_empty() {
                    let p: Vec<String> = params.iter().map(|(n, t)| format!("{n}: {}", t.to_rbi())).collect();
                    s.push_str(&format!(".params({})", p.join(", ")));
                }
                match **returns {
                    Type::Void => s.push_str(".void"),
                    ref r => s.push_str(&format!(".returns({})", r.to_rbi())),
                }
                s
            }
        }
    }

    /// Type#rbs_string (RBI's TypePrinter). Err: a TypeAlias, which the printer does not handle.
    pub fn rbs_string(&self) -> Result<String, Error> {
        let join = |ts: &[Type], sep: &str| -> Result<String, Error> {
            Ok(ts.iter().map(Type::rbs_string).collect::<Result<Vec<_>, _>>()?.join(sep))
        };
        Ok(match self {
            Type::Simple(n) => translate_t_type(&n.chars().filter(|c| !c.is_ascii_whitespace()).collect::<String>()),
            Type::Boolean => "bool".into(),
            Type::Generic(n, ts) => format!(
                "{}[{}]",
                translate_t_type(&n.chars().filter(|c| !c.is_ascii_whitespace()).collect::<String>()),
                join(ts, ", ")?
            ),
            Type::Anything => "top".into(),
            Type::Void => "void".into(),
            Type::NoReturn => "bot".into(),
            Type::Untyped => "untyped".into(),
            Type::SelfType => "self".into(),
            Type::AttachedClass => "instance".into(),
            Type::Nilable(t) if matches!(**t, Type::Proc { .. }) => format!("({})?", t.rbs_string()?),
            Type::Nilable(t) => format!("{}?", t.rbs_string()?),
            Type::ClassOf(t, p) if p.is_empty() => format!("singleton({})", t.rbs_string()?),
            Type::ClassOf(t, p) => format!("singleton({})[{}]", t.rbs_string()?, join(p, ", ")?),
            Type::All(ts) => format!("({})", join(ts, " & ")?),
            Type::Any(ts) => format!("({})", join(ts, " | ")?),
            Type::Tuple(ts) => format!("[{}]", join(ts, ", ")?),
            Type::Shape(fields) => {
                let mut f = Vec::new();
                for (k, t) in fields {
                    let key = match k {
                        Key::Str(n) => format!("\"{n}\" => "),
                        Key::Sym(n) if is_plain_key(n) => format!("{n}: "),
                        Key::Sym(n) => format!("\"{n}\": "),
                        Key::Other(_) => String::new(),
                    };
                    f.push(format!("{key}{}", t.rbs_string()?));
                }
                format!("{{{}}}", f.join(", "))
            }
            Type::Proc { params, returns, bind } => {
                let mut s = String::from("^");
                if !params.is_empty() {
                    let p: Vec<String> =
                        params.iter().map(|(n, t)| Ok(format!("{} {n}", t.rbs_string()?))).collect::<Result<_, Error>>()?;
                    s.push_str(&format!("({}) ", p.join(", ")));
                }
                if let Some(b) = bind {
                    s.push_str(&format!("[self: {}] ", b.rbs_string()?));
                }
                s.push_str(&format!("-> {}", returns.rbs_string()?));
                s
            }
            Type::TypeParameter(n) => n.clone(),
            Type::Class(t) => format!("Class[{}]", t.rbs_string()?),
            Type::Module(t) => format!("Module[{}]", t.rbs_string()?),
            Type::TypeAlias(..) => return Err(Error::Other),
        })
    }

    /// Type#normalize.
    fn normalize(&self) -> Type {
        match self {
            Type::Boolean => Type::Any(vec![Type::Simple("TrueClass".into()), Type::Simple("FalseClass".into())]),
            Type::Nilable(t) => Type::Any(vec![Type::Simple("NilClass".into()), t.normalize()]),
            Type::TypeAlias(n, t) => Type::TypeAlias(n.clone(), Box::new(t.normalize())),
            Type::All(ts) | Type::Any(ts) => {
                let all = matches!(self, Type::All(_));
                let mut flat: Vec<Type> = Vec::new();
                for t in ts {
                    match t.normalize() {
                        // Normalized already: normalizing again changes nothing and takes exponential time.
                        Type::All(inner) if all => flat.extend(inner),
                        Type::Any(inner) if !all => flat.extend(inner),
                        t => flat.push(t),
                    }
                }
                let flat = uniq(flat);
                if flat.len() == 1 {
                    flat.into_iter().next().unwrap()
                } else if all {
                    Type::All(flat)
                } else {
                    Type::Any(flat)
                }
            }
            t => t.clone(),
        }
    }

    /// Type#simplify.
    pub fn simplify(&self) -> Type {
        match self {
            Type::Nilable(t) => match **t {
                Type::Nilable(_) | Type::Untyped => t.simplify(),
                _ => self.clone(),
            },
            Type::TypeAlias(n, t) => Type::TypeAlias(n.clone(), Box::new(t.simplify())),
            Type::All(_) => match self.normalize() {
                Type::All(ts) => Type::All(ts.iter().map(Type::simplify).collect()),
                t => t.simplify(),
            },
            Type::Any(_) => {
                let Type::Any(ts) = self.normalize() else { return self.normalize().simplify() };
                let mut types: Vec<Type> = ts.iter().map(Type::simplify).collect();
                if types.contains(&Type::Untyped) {
                    return Type::Untyped;
                }
                let named = |t: &Type, n: &str| matches!(t, Type::Simple(s) if s == n);
                if types.iter().any(|t| named(t, "TrueClass")) && types.iter().any(|t| named(t, "FalseClass")) {
                    types.retain(|t| !named(t, "TrueClass") && !named(t, "FalseClass"));
                    types.push(Type::Boolean);
                }
                let mut nilable = false;
                let types: Vec<Type> = types
                    .into_iter()
                    .filter_map(|t| match t {
                        Type::Simple(ref s) if s == "NilClass" => {
                            nilable = true;
                            None
                        }
                        Type::Nilable(inner) => {
                            nilable = true;
                            Some(*inner)
                        }
                        t => Some(t),
                    })
                    .collect();
                let types = uniq(types);
                let ty = if types.len() == 1 { types.into_iter().next().unwrap() } else { Type::Any(types) };
                if nilable { Type::Nilable(Box::new(ty)) } else { ty }
            }
            t => t.clone(),
        }
    }
}

/// Array#uniq with Type#eql? (composites compare order-insensitively).
fn uniq(types: Vec<Type>) -> Vec<Type> {
    let mut out: Vec<Type> = Vec::new();
    for t in types {
        if !out.iter().any(|o| same(o, &t)) {
            out.push(t);
        }
    }
    out
}

fn same(a: &Type, b: &Type) -> bool {
    match (a, b) {
        (Type::All(x), Type::All(y)) | (Type::Any(x), Type::Any(y)) => {
            let key = |v: &[Type]| {
                let mut k: Vec<String> = v.iter().map(Type::to_rbi).collect();
                k.sort();
                k
            };
            key(x) == key(y)
        }
        _ => a == b,
    }
}

fn is_plain_key(n: &str) -> bool {
    let b = n.as_bytes();
    !b.is_empty()
        && (b[0].is_ascii_alphabetic() || b[0] == b'_')
        && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_')
}

fn translate_t_type(name: &str) -> String {
    match name {
        "T::Array" => "Array",
        "T::Enumerable" => "Enumerable",
        "T::Enumerator" => "Enumerator",
        "T::Enumerator::Chain" => "Enumerator::Chain",
        "T::Enumerator::Lazy" => "Enumerator::Lazy",
        "T::Hash" => "Hash",
        "T::Set" => "Set",
        "T::Range" => "Range",
        n => n,
    }
    .to_string()
}

/// `RBI::Type.parse_string(source).rbs_string`, as the cops use it (a TypeAlias is an Other error).
pub fn rbs_of(source: &str) -> Result<String, Error> {
    parse_string(source)?.rbs_string()
}

/// RBSParser.rbs_annotation_after: the `#:` comment trailing the node on its last line (only
/// spaces and tabs between them) and its non-empty annotation, stripped.
pub fn rbs_annotation_after(src: &Source, end: usize) -> Option<(usize, usize, String)> {
    let line = src.line_of(end);
    let comment = src.comments.iter().filter(|c| src.line_of(c.start) == line).find(|c| {
        c.start >= end && src.text[end..c.start].bytes().all(|b| b == b' ' || b == b'\t')
    })?;
    let text = src.slice(comment.start, comment.end);
    let annotation = crate::helpers::ruby_string::strip(text.strip_prefix("#:")?);
    (!annotation.is_empty()).then(|| (comment.start, comment.end, annotation.to_string()))
}


// ---- RBI methods and sigs: RBSPrinter#print_method_sig and Printer#print_sig_as_line ----

/// An RBI method parameter (RBI::Parser::TreeBuilder#parse_params).
#[derive(Clone, Debug, PartialEq)]
pub enum MethodParam {
    Req(String),
    Opt(String),
    Rest(Option<String>),
    Kw(String),
    KwOpt(String),
    KwRest(Option<String>),
    Block(Option<String>),
    NoKw,
    Forwarding,
}

impl MethodParam {
    fn name(&self) -> Option<&str> {
        match self {
            MethodParam::Req(n) | MethodParam::Opt(n) | MethodParam::Kw(n) | MethodParam::KwOpt(n) => Some(n),
            MethodParam::Rest(n) | MethodParam::KwRest(n) | MethodParam::Block(n) => n.as_deref(),
            MethodParam::NoKw | MethodParam::Forwarding => None,
        }
    }
}

/// An RBI::Sig. Parameter and return types are kept as Types (the RBS printer parses strings).
#[derive(Clone, Debug, Default)]
pub struct Sig {
    pub params: Vec<(String, Type)>,
    pub returns: Type,
    pub type_params: Vec<String>,
    pub is_abstract: bool,
    pub is_override: bool,
    pub allow_incompatible: Option<&'static str>,
    pub is_overridable: bool,
    pub is_final: bool,
    pub without_runtime: bool,
    pub checked: Option<String>,
    pub bind: Option<Type>,
}

/// RBSPrinter#print_method_sig_content (positional names off). Err(Other): RBI raises.
pub fn print_method_sig(method: &[MethodParam], sig: &Sig, multiline: bool) -> Result<String, Error> {
    let mut out = String::new();
    if !sig.type_params.is_empty() {
        out.push_str(&format!("[{}] ", sig.type_params.join(", ")));
    }
    let no_kw: Vec<&MethodParam> = method.iter().filter(|p| **p == MethodParam::NoKw).collect();
    let method_params: Vec<&MethodParam> = method.iter().filter(|p| **p != MethodParam::NoKw).collect();
    if no_kw.len() > 1 || sig.params.len() != method_params.len() {
        return Err(Error::Other);
    }
    let mut block = None;
    let mut items: Vec<String> = Vec::new();
    for ((name, ty), m) in sig.params.iter().zip(&method_params) {
        if let MethodParam::Block(_) = m {
            if block.is_some() {
                return Err(Error::Other);
            }
            block = Some(ty);
            continue;
        }
        if let Some(mn) = m.name()
            && mn != name
        {
            return Err(Error::Other);
        }
        let t = ty.rbs_string()?;
        items.push(match m {
            MethodParam::Req(_) => t,
            MethodParam::Opt(_) => format!("?{t}"),
            MethodParam::Rest(_) => format!("*{t}"),
            MethodParam::Kw(_) => format!("{name}: {t}"),
            MethodParam::KwOpt(_) => format!("?{name}: {t}"),
            MethodParam::KwRest(None) => format!("**{t}"),
            MethodParam::KwRest(Some(_)) => format!("**{t} {name}"),
            _ => return Err(Error::Other),
        });
    }
    if !no_kw.is_empty() {
        items.push("**nil".into());
    }
    if !items.is_empty() {
        if multiline {
            out.push_str("(\n");
            let n = items.len();
            for (i, it) in items.iter().enumerate() {
                out.push_str(&format!("  {it}{}\n", if i + 1 < n { "," } else { "" }));
            }
            out.push_str(") ");
        } else {
            out.push_str(&format!("({}) ", items.join(", ")));
        }
    }
    if let Some(bt) = block {
        let (mut nilable, mut bt) = (false, bt);
        if let Type::Nilable(inner) = bt {
            nilable = true;
            bt = inner;
        }
        let rbs = bt.rbs_string()?;
        let mut ts = rbs.strip_prefix('^').unwrap_or(&rbs).to_string();
        let mut print = true;
        match bt {
            Type::Untyped => {
                ts = "(?) -> untyped".into();
                nilable = true;
            }
            Type::Simple(n) if n == "NilClass" => print = false,
            Type::Simple(_) => ts = "(?) -> untyped".into(),
            _ => {}
        }
        if print {
            out.push_str(&if nilable { format!("?{{ {ts} }} ") } else { format!("{{ {ts} }} ") });
        }
    }
    out.push_str(&format!("-> {}", sig.returns.rbs_string()?));
    Ok(out)
}

/// RBI Printer#print_sig_as_line (one line, no newline).
pub fn sig_string(sig: &Sig) -> String {
    let mut s = String::new();
    if sig.without_runtime {
        s.push_str("::T::Sig::WithoutRuntime.");
    }
    s.push_str("sig");
    if sig.is_final {
        s.push_str("(:final)");
    }
    s.push_str(" { ");
    let mut modifiers = Vec::new();
    if sig.is_abstract {
        modifiers.push("abstract".to_string());
    }
    if sig.is_override {
        modifiers.push(match sig.allow_incompatible {
            Some(v) => format!("override(allow_incompatible: {v})"),
            None => "override".into(),
        });
    }
    if sig.is_overridable {
        modifiers.push("overridable".into());
    }
    if let Some(b) = &sig.bind {
        modifiers.push(format!("bind({})", b.to_rbi()));
    }
    if !sig.type_params.is_empty() {
        modifiers.push(format!("type_parameters({})", sig.type_params.iter().map(|t| format!(":{t}")).collect::<Vec<_>>().join(", ")));
    }
    if let Some(c) = &sig.checked {
        modifiers.push(format!("checked(:{c})"));
    }
    for m in modifiers {
        s.push_str(&m);
        s.push('.');
    }
    if !sig.params.is_empty() {
        let p: Vec<String> = sig
            .params
            .iter()
            .map(|(n, t)| {
                let name = if matches!(n.as_str(), "*" | "**" | "&") { format!("\"{n}\"") } else { n.clone() };
                format!("{name}: {}", t.to_rbi())
            })
            .collect();
        s.push_str(&format!("params({}).", p.join(", ")));
    }
    match &sig.returns {
        Type::Void => s.push_str("void"),
        t => s.push_str(&format!("returns({})", t.to_rbi())),
    }
    s.push_str(" }");
    s
}

/// A def's (or accessor's) RBI method parameters. Err(Other): a destructuring parameter, which
/// RBI's TreeBuilder raises on.
pub fn method_params(node: &Node) -> Result<Vec<MethodParam>, Error> {
    let Some(def) = node.as_def_node() else { return Ok(Vec::new()) };
    let Some(p) = def.parameters() else { return Ok(Vec::new()) };
    let name = |c: ruby_prism::ConstantId| String::from_utf8_lossy(c.as_slice()).into_owned();
    let mut out = Vec::new();
    let nodes: Vec<Node> = p
        .requireds()
        .iter()
        .chain(p.optionals().iter())
        .chain(p.rest())
        .chain(p.posts().iter())
        .chain(p.keywords().iter())
        .chain(p.keyword_rest())
        .chain(p.block().map(|b| b.as_node()))
        .collect();
    for n in nodes {
        out.push(match &n {
            Node::RequiredParameterNode { .. } => MethodParam::Req(name(n.as_required_parameter_node().unwrap().name())),
            Node::OptionalParameterNode { .. } => MethodParam::Opt(name(n.as_optional_parameter_node().unwrap().name())),
            Node::RestParameterNode { .. } => MethodParam::Rest(n.as_rest_parameter_node().unwrap().name().map(name)),
            Node::RequiredKeywordParameterNode { .. } => {
                MethodParam::Kw(name(n.as_required_keyword_parameter_node().unwrap().name()))
            }
            Node::OptionalKeywordParameterNode { .. } => {
                MethodParam::KwOpt(name(n.as_optional_keyword_parameter_node().unwrap().name()))
            }
            Node::KeywordRestParameterNode { .. } => MethodParam::KwRest(n.as_keyword_rest_parameter_node().unwrap().name().map(name)),
            Node::BlockParameterNode { .. } => MethodParam::Block(n.as_block_parameter_node().unwrap().name().map(name)),
            Node::NoKeywordsParameterNode { .. } => MethodParam::NoKw,
            Node::ForwardingParameterNode { .. } => MethodParam::Forwarding,
            _ => return Err(Error::Other),
        });
    }
    Ok(out)
}

/// Why a Spoom translation is not done: the port does not cover it (the correction is withheld),
/// or Spoom/RBI raise (a cop error).
#[derive(Debug, PartialEq)]
pub enum Tr {
    Unsupported,
    Raise,
}

impl From<Error> for Tr {
    fn from(e: Error) -> Tr {
        match e {
            Error::Type | Error::Other => Tr::Raise,
        }
    }
}

/// A parameter's name for RBI's `anonymous_param_name`.
fn anonymous_name(m: &MethodParam) -> Option<String> {
    match m {
        MethodParam::Rest(_) => Some("*".to_string()),
        MethodParam::KwRest(_) => Some("**".to_string()),
        MethodParam::Block(_) => Some("&".to_string()),
        // No name at all, which prints no Ruby.
        MethodParam::NoKw => Some(String::new()),
        _ => None,
    }
}

/// MethodTypeTranslator: the sig of a method type for the def's parameters. None on an RBI error (the
/// signature is skipped).
fn translate_method_type(mt: rbs::MethodType, method: &[MethodParam]) -> Option<Sig> {
    let mut sig = Sig { type_params: mt.type_params, ..Default::default() };
    let f = mt.function;
    let positional = |(t, n): rbs::Param, index: usize| {
        let named = |m: &MethodParam| m.name().map(str::to_string).or_else(|| anonymous_name(m));
        Some((n.or_else(|| method.get(index).and_then(named))?, t))
    };
    let mut index = 0;
    for p in f.required.into_iter().chain(f.optional).chain(f.rest).chain(f.trailing) {
        sig.params.push(positional(p, index)?);
        index += 1;
    }
    for (n, t) in f.req_kw.into_iter().chain(f.opt_kw) {
        sig.params.push((n, t));
        index += 1;
    }
    if let Some(p) = f.rest_kw
        && !f.no_kw
    {
        sig.params.push(positional(p, index)?);
    }
    sig.returns = f.returns;
    if let Some(b) = mt.block {
        let param = method.iter().find(|m| matches!(m, MethodParam::Block(_)))?;
        let name = param.name().unwrap_or("&").to_string();
        sig.params.push((name, if b.required { b.proc } else { Type::Nilable(Box::new(b.proc)) }));
    }
    Some(sig)
}

/// The `#` comments written inside an RBS comment, as lines above its translation.
fn preserve_comments(rbs: &str) -> String {
    rbs::inner_comments(rbs).iter().map(|c| format!("{c}\n")).collect()
}

/// Spoom's RBS comment to sig translation (HumanReadableTranslator) of the comment lines above a
/// def or accessor (`rbs_source`, one comment per line), as the cop's translated prefix.
pub fn rbs_comments_to_sigs(rbs_source: &str, node: &Node) -> Result<rbs::Parsed<String>, Tr> {
    let lines: Vec<&str> = rbs_source.split('\n').collect();
    let accessor = node.as_call_node();
    // node_rbs_comments, from the last comment to the first: annotations and signatures (a `#: ` line
    // and the `#|` lines below it).
    let mut annotations: Vec<&str> = Vec::new();
    let mut signatures: Vec<(usize, usize, String)> = Vec::new();
    let mut aliases: Vec<(usize, usize, String)> = Vec::new();
    let (mut continued, mut alias_continued): (Vec<usize>, Vec<usize>) = (Vec::new(), Vec::new());
    for (i, l) in lines.iter().enumerate().rev() {
        let join = |s: &str, more: &mut Vec<usize>| {
            let (mut s, mut end) = (s.to_string(), i);
            for j in more.drain(..).rev() {
                s = format!("{s}\n{}", &lines[j][2..]);
                end = j;
            }
            (i, end, s)
        };
        if l.starts_with("#|") {
            continued.push(i);
            alias_continued.push(i);
            continue;
        }
        let rbs = l.strip_prefix("#:").map(crate::helpers::ruby_string::strip);
        // collect_type_aliases
        match rbs {
            Some(s) if s.starts_with("type ") => aliases.push(join(s, &mut alias_continued)),
            _ => alias_continued.clear(),
        }
        if l.starts_with("# @") {
            annotations.push(crate::helpers::ruby_string::strip(&l[1..]));
        } else if l.starts_with("#: ") {
            let signature = join(rbs.unwrap(), &mut continued);
            if !signature.2.starts_with("type ") {
                signatures.insert(0, signature);
            }
        } else if !l.starts_with('#') {
            return Err(Tr::Unsupported);
        }
    }
    let fail = |f: rbs::Fail| match f {
        rbs::Fail::Syntax => Ok(()),
        rbs::Fail::Unsupported => Err(Tr::Unsupported),
    };
    let mut odd_name = false;
    // The lines each translation replaces.
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    for (start, end, s) in &aliases {
        match rbs::parse_type_alias(s) {
            Ok(((name, t), odd)) => {
                odd_name |= odd;
                let text = format!("{}{name} = ::T.type_alias {{ {} }}", preserve_comments(s), t.to_rbi());
                edits.push((*start, *end, text));
            }
            Err(f) => fail(f)?,
        }
    }
    let method = if signatures.is_empty() { Vec::new() } else { method_params(node).map_err(|_| Tr::Raise)? };
    for (start, end, s) in &signatures {
        let mut odd_here = false;
        let mut sig = if let Some(c) = &accessor {
            let t = match rbs::parse_type(s) {
                Ok((t, odd)) => {
                    odd_here = odd;
                    t
                }
                Err(f) => {
                    fail(f)?;
                    continue;
                }
            };
            let mut sig = Sig { returns: t.clone(), ..Default::default() };
            if crate::ast::method_name(c) == "attr_writer" {
                let args = crate::ast::call_args(c);
                let [a] = args.as_slice() else { return Err(Tr::Raise) };
                sig.params.push((crate::ast::node_text(a).chars().skip(1).collect(), t));
            }
            sig
        } else {
            let mt = match rbs::parse_method_type(s) {
                Ok((mt, odd)) => {
                    odd_here = odd;
                    mt
                }
                Err(f) => {
                    fail(f)?;
                    continue;
                }
            };
            // `(?) -> T`: MethodTypeTranslator asks the untyped function for its parameters.
            if mt.function.untyped {
                return Err(Tr::Raise);
            }
            let Some(sig) = translate_method_type(mt, &method) else { continue };
            sig
        };
        for a in &annotations {
            match *a {
                "@abstract" => sig.is_abstract = true,
                "@final" => sig.is_final = true,
                "@override" => sig.is_override = true,
                "@override(allow_incompatible: true)" => {
                    sig.is_override = true;
                    sig.allow_incompatible = Some("true");
                }
                "@override(allow_incompatible: :visibility)" => {
                    sig.is_override = true;
                    sig.allow_incompatible = sig.allow_incompatible.or(Some(":visibility"));
                }
                "@overridable" => sig.is_overridable = true,
                "@without_runtime" => sig.without_runtime = true,
                _ => {}
            }
        }
        if let Some(d) = node.as_def_node()
            && matches!(d.name().as_slice(), b"method_added" | b"singleton_method_added")
        {
            sig.without_runtime = true;
        }
        odd_name |= odd_here;
        edits.push((*start, *end, format!("{}{}", preserve_comments(s), sig_string(&sig))));
    }
    edits.sort();
    if edits.windows(2).any(|w| w[1].0 <= w[0].1) {
        return Err(Tr::Unsupported);
    }
    let mut out: Vec<&str> = Vec::new();
    let mut at = 0;
    for (start, end, text) in &edits {
        out.extend(&lines[at..*start]);
        out.push(text);
        at = end + 1;
    }
    out.extend(&lines[at..]);
    Ok((out.join("\n") + "\n", odd_name))
}

/// SigBuilder: an RBI::Sig from a sig call, with its parameter and return types as written.
struct SigBuilder {
    sig: Sig,
    params: Vec<(String, String)>,
    returns: String,
}

impl<'pr> ruby_prism::Visit<'pr> for SigBuilder {
    fn visit_call_node(&mut self, c: &ruby_prism::CallNode<'pr>) {
        let args = args(c);
        let argument = || {
            let a = args.first()?;
            // type_string: a shape without braces gets them.
            let braceless = a.as_keyword_hash_node().is_some_and(|h| {
                h.elements().iter().all(|e| e.as_assoc_node().is_some_and(|e| e.operator_loc().is_some()))
            });
            Some(if braceless { format!("{{{}}}", slice(a)) } else { slice(a).to_string() })
        };
        let message = c.message_loc().map_or(&b""[..], |l| l.as_slice());
        match message {
            b"sig" => {
                let receiver = c.receiver();
                self.sig.without_runtime = receiver.is_some_and(|r| slice(&r).contains("T::Sig::WithoutRuntime"));
                for a in &args {
                    self.sig.is_final = slice(a) == ":final";
                }
            }
            b"abstract" => self.sig.is_abstract = true,
            b"override" => {
                self.sig.is_override = true;
                let hash = args.iter().find_map(|a| a.as_keyword_hash_node());
                let incompatible = |value: &str| {
                    hash.as_ref().is_some_and(|h| {
                        h.elements().iter().filter_map(|e| e.as_assoc_node()).any(|e| {
                            slice(&e.key()) == "allow_incompatible:" && slice(&e.value()) == value
                        })
                    })
                };
                self.sig.allow_incompatible = ["true", ":visibility"].into_iter().find(|v| incompatible(v));
            }
            b"overridable" => self.sig.is_overridable = true,
            b"params" => {
                if let Some(a) = c.arguments() {
                    self.visit_arguments_node(&a);
                }
            }
            b"returns" => self.returns = argument().unwrap_or(std::mem::take(&mut self.returns)),
            b"type_parameters" => {
                self.sig.type_params.extend(args.iter().map(|a| {
                    let name = slice(a);
                    name.strip_prefix(':').unwrap_or(name).to_string()
                }));
            }
            b"void" => self.returns = "void".into(),
            _ => {}
        }
        if let Some(r) = c.receiver() {
            self.visit(&r);
        }
        if let Some(b) = c.block() {
            self.visit(&b);
        }
    }

    fn visit_assoc_node(&mut self, a: &ruby_prism::AssocNode<'pr>) {
        let key = a.key();
        let name = match key.as_symbol_node() {
            Some(s) => String::from_utf8_lossy(s.unescaped()).into_owned(),
            None => slice(&key).strip_suffix(':').unwrap_or(slice(&key)).to_string(),
        };
        self.params.push((name, slice(&a.value()).to_string()));
    }
}

/// Spoom's sigs to RBS comments translation (`positional_names: false`) of `source`, the sig nodes'
/// region with the runtime receivers dropped, for the def or accessor `node`: the translated
/// prefix. Ok(None): a sig is left untranslated (the cop then makes no correction).
pub fn sigs_to_rbs_comments(source: &str, node: &Node) -> Result<Option<String>, Tr> {
    // The translation replaces the character after a sig too, a newline after the last one.
    let source = format!("{source}\n");
    let result = ruby_prism::parse(source.as_bytes());
    if result.errors().next().is_some() {
        return Err(Tr::Raise);
    }
    let program = result.node();
    let stmts: Vec<Node> = program.as_program_node().unwrap().statements().body().iter().collect();
    let accessor = node.as_call_node().map(|c| crate::ast::method_name(&c).to_string());
    // (builder, start and end offsets, written over several lines)
    let mut sigs: Vec<(SigBuilder, usize, usize, bool)> = Vec::new();
    for st in &stmts {
        let Some(c) = st.as_call_node().filter(|c| c.message_loc().is_some_and(|l| l.as_slice() == b"sig")) else {
            // Code between two sigs, kept unless Spoom translates something in it.
            if ["sig", "attr_", "def", "type_member"].iter().any(|w| slice(st).contains(w)) {
                return Err(Tr::Unsupported);
            }
            continue;
        };
        let receiver = c.receiver();
        if !receiver.is_none_or(|r| r.as_self_node().is_some() || slice(&r).contains("T::Sig::WithoutRuntime")) {
            return Ok(None);
        }
        let mut b = SigBuilder { sig: Sig::default(), params: Vec::new(), returns: "void".into() };
        ruby_prism::Visit::visit_call_node(&mut b, &c);
        let (start, end) = (st.location().start_offset(), st.location().end_offset());
        sigs.push((b, start, end, source[start..end].contains('\n')));
    }
    if sigs.is_empty() || (accessor.is_some() && sigs.iter().any(|s| s.0.sig.is_abstract)) {
        return Ok(None);
    }
    let method = method_params(node).map_err(|_| Tr::Raise)?;
    let any = |f: &dyn Fn(&Sig) -> bool| sigs.iter().any(|s| f(&s.0.sig));
    let mut annotations = String::new();
    if any(&|s| s.without_runtime) {
        annotations.push_str("# @without_runtime\n");
    }
    if any(&|s| s.is_final) {
        annotations.push_str("# @final\n");
    }
    if any(&|s| s.is_abstract) {
        annotations.push_str("# @abstract\n");
    }
    if any(&|s| s.is_override) {
        let value = ["true", ":visibility"].into_iter().find(|v| any(&|s| s.allow_incompatible == Some(v)));
        annotations.push_str("# @override");
        if let Some(v) = value {
            annotations.push_str(&format!("(allow_incompatible: {v})"));
        }
        annotations.push('\n');
    }
    if any(&|s| s.is_overridable) {
        annotations.push_str("# @overridable\n");
    }
    let mut result = annotations;
    let mut at = 0;
    for (b, start, end, multiline) in sigs {
        let mut sig = b.sig;
        let parse = |s: &str| parse_string(s).map_err(|_| Tr::Raise);
        let text = match &accessor {
            // print_attr_sig reads one type only.
            Some(m) if m == "attr_writer" && !b.params.is_empty() && b.returns == "void" => {
                parse(&b.params[0].1)?.rbs_string()?
            }
            Some(_) => parse(&b.returns)?.rbs_string()?,
            None => {
                sig.params = b.params.iter().map(|(n, t)| Ok((n.clone(), parse(t)?))).collect::<Result<_, Tr>>()?;
                sig.returns = parse(&b.returns)?;
                print_method_sig(&method, &sig, multiline)?
            }
        };
        let line_start = source[..start].rfind('\n').map_or(0, |i| i + 1);
        let indent = " ".repeat(start - line_start);
        result.push_str(source.get(at..start).unwrap_or(""));
        result.push_str("#: ");
        result.push_str(&text.replace('\n', &format!("\n{indent}#| ")));
        result.push('\n');
        at = end + source[end..].chars().next().map_or(0, char::len_utf8);
    }
    result.push_str(&source[at..]);
    Ok(Some(result))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rbs(s: &str) -> String {
        rbs_of(s).unwrap()
    }

    #[test]
    fn rbs_strings() {
        assert_eq!(rbs("T.nilable(T::Array[String])"), "Array[String]?");
        assert_eq!(rbs("T.any(String, Symbol)"), "(String | Symbol)");
        assert_eq!(rbs("T.class_of(Foo)"), "singleton(Foo)");
        assert_eq!(rbs("T.proc.params(x: Integer).returns(String)"), "^(Integer x) -> String");
        assert_eq!(rbs("T::Hash[Symbol, T::Boolean]"), "Hash[Symbol, bool]");
        assert_eq!(rbs("T.nilable(T.proc.void)"), "(^-> void)?");
        assert_eq!(rbs("{a: Integer, 'b' => String}"), "{a: Integer, \"b\" => String}");
        assert_eq!(parse_string("T.something_weird(Integer)"), Err(Error::Type));
        assert_eq!(parse_string("type"), Err(Error::Type));
        assert_eq!(
            Type::Any(vec![Type::Simple("NilClass".into()), Type::Simple("String".into())]).simplify().to_rbi(),
            "::T.nilable(String)"
        );
    }
}
