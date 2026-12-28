# typed: true
# @without_runtime
FooBar = ::T.type_alias { T }
::T::Sig::WithoutRuntime.sig { returns(::T.untyped) }
def self.foo(a, &); end
