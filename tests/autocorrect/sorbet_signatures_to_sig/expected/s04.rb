# typed: true
# @override(allow_incompatible: :visibility)
# @param x
sig { override(allow_incompatible: :visibility).params(a: T, e: NilClass, b: MyAlias).returns({ e: ::T.nilable(Return) }) }
def foo(a, b, *r); end
