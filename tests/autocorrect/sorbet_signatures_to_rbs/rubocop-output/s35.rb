# typed: true
class A
  sig { params(a: T::Class[Foo], r: T.attached_class, blk: T::Class[Foo]).void }
  def foo(a, *r, &blk); end
end
