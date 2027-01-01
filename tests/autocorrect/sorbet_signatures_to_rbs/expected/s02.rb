# typed: true
self.sig { returns(T::Class[Foo]).params(a: T.proc.params(x: Integer).void, b: T.anything, k: T::Boolean, l: T.self_type, kr: T::Array[Integer], blk: "a" => Integer) }
def foo(a, b, k:, l: 1, **kr, &blk); end
