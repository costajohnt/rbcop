# typed: true
class A
  sig { overridable.params(l: T.class_of(Foo)[Bar], blk: T.nilable(String)).returns(T.untyped) }
  def foo(l: 1, &blk); end
end
