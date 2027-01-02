# typed: true
::T::Sig::WithoutRuntime.sig(:final) { params(r: {a: Integer, "b" => String}).void }
def foo(*r)
  1
end
