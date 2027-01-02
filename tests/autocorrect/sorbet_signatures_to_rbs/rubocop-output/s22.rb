# typed: true
sig do
  void
    .params(l: T::Array[Integer])
    .checked(:never)
    .override
end; ::T::Sig::WithoutRuntime.sig { params(l: T.nilable(T.proc.bind(Foo).returns(Integer))).returns(T.all(A, B)) } # e
def foo(l: 1)
  1
end
