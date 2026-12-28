# typed: true
class A
  T::Sig::WithoutRuntime.sig do
    params(a: NilClass, b: T::Enumerable[E], blk: NilClass)
      .void
  end
  def self.foo(a, b, &blk); end
end
