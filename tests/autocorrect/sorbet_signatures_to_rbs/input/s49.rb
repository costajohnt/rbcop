# typed: true
class A
  ::T::Sig::WithoutRuntime.sig { params(a: T.anything).void }
  def self.foo(a)
    1
  end
end
