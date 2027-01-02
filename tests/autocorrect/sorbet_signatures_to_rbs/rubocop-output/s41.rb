# typed: true
class A
  T::Sig::WithoutRuntime.sig { params(x: T.noreturn).void } # e
  attr_accessor :x
end
