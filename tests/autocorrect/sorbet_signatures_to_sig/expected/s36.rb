# typed: true
# @final
# note
# e
sig(:final) { params(a: ::T.proc.params(arg0: Boolish, arg1: ::T.class_of(::Array), arg2: ::T.all(::T.nilable(MyAlias), String, Integer)).void, l: String).void }
def foo=(a, l: 1, **); end
