# typed: true
self.sig do
  params(r: NilClass, k: T::Array[Integer], l: T::Array[Integer])
    .returns(::T::Hash[Symbol, T.untyped])
end
#: (*untyped, k: untyped, ?l: untyped) -> untyped
def foo(*r, k:, l: 1)
  1
end
