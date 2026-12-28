# typed: true
class A
  ::T::Sig::WithoutRuntime.sig { params(kr: T::Array[Integer]).returns(T.noreturn) } # e
  def foo(**kr); end
end
