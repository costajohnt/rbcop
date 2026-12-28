# typed: true
class A
  T::Sig::WithoutRuntime.sig { params(a: Foo::Bar, b: T.nilable(T.proc.bind(Foo).returns(Integer)), k: Foo::Bar, kr: T.type_parameter(:U)).void }
  def self.foo(a, b, k:, **kr)
    1
  end
end
