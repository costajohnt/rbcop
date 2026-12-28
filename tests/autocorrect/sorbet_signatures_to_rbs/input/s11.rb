# typed: true
sig(:final) { overridable.params(a: T.proc.params(x: Integer).void, b: T.class_of(Foo)).returns(T::Array[Integer]) }
def self.foo(a, b); end
