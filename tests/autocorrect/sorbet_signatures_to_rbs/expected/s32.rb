# typed: true
class A
  # @overridable
#: (?l: singleton(Foo)[Bar]) ?{ (?) -> untyped } -> untyped
  def foo(l: 1, &blk); end
end
