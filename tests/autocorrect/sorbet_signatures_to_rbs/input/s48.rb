# typed: true
sig { type_parameters(:U, :V).params(a: T.class_of(Foo), b: T.nilable(T.proc.bind(Foo).returns(Integer)), k: T.anything).void } # e
def foo(a, b, k:, **nil)
  1
end
