# typed: true
class A
  T::Sig::WithoutRuntime.sig { params(a: foo, b: T.attached_class, k: T::Boolean, blk: T.proc.params(x: Integer).void).returns(T::Class[Foo]) }
  def self.foo(a, b, k:, &blk); end
end
