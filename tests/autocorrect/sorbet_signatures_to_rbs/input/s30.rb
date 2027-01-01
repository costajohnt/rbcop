# typed: true
self.sig do
  params(r: NilClass, k: T::Array[Integer], l: T::Array[Integer])
    .returns(::T::Hash[Symbol, T.untyped])
end
def foo(*r, k:, l: 1)
  1
end
