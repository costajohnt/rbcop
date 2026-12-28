# typed: true
class A
  #: (Class[Foo], *instance) { Class[Foo] } -> void
  def foo(a, *r, &blk); end
end
