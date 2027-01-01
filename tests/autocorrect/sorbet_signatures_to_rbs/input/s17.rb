# typed: true
sig { params(a: T.self_type, blk: T.proc.params(x: Integer).void).returns(T.self_type) } # e
T::Sig::WithoutRuntime.sig { params(a: T.anything, blk: T::Boolean).void }
def foo(a, **nil, &blk); end
