# typed: true
# @param x
# @override(allow_incompatible: true)
sig { override(allow_incompatible: true).params(a: ::T.nilable({}), q: ::T.nilable({ "b c" => ::T.all(T, ::T.untyped) }), q: { "'\\ \\n" => ::T.nilable(T) }).returns(Symbol) }
def foo(a, b, o = 1, l: 1); end
