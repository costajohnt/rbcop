# typed: true
class A
  # @override(allow_incompatible: true)
  # @override
  #: (((Foo::my_alias & Integer & NilClass))? if, ?void: U?) -> Integer[::Foo[Integer | Array], Foo::my_alias[["a", bool, NilClass], void],]
  def self.foo(a, b, o = 1, l: 1); end
end
