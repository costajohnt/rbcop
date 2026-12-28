# typed: true
::T::Sig::WithoutRuntime.sig { override(allow_incompatible: true).override.params(a: T.self_type, b: NilClass).returns(Integer) } # e
def self.foo(a, b)
  1
end
