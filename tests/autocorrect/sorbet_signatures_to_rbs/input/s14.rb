# typed: true
class A
  T::Sig::WithoutRuntime.sig { type_parameters(:U).overridable.returns(String) } # e
  def self.foo; end
end
