# typed: true
class A
  T::Sig.sig { params(x: {a: Integer, "b" => String}).void }
  attr_accessor :x
end
