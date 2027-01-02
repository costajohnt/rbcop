# typed: true
::T::Sig::WithoutRuntime.sig { params(a: foo, b: Integer, k: T.class_of(Foo)[Bar], blk: Integer).void.bind(Foo).on_failure(:raise) }
def foo(a, b, k:, **nil, &blk)
  1
end
