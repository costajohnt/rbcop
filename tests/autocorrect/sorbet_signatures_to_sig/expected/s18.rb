# typed: true
class A
  # @override(allow_incompatible: true)
  # @override
  sig { override(allow_incompatible: true).params(if: ::T.nilable(::T.all(Foo::MyAlias, Integer, NilClass)), void: ::T.nilable(U)).returns(Integer[::Foo[::T.any(Integer, Array)], Foo::MyAlias]) }
  def self.foo(a, b, o = 1, l: 1); end
end
