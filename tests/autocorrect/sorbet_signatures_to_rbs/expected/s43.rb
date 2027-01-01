# typed: true
class A
  ::T::Sig::WithoutRuntime.sig { bind(Foo).params(a: T.nilable(T.proc.bind(Foo).returns(Integer)), r: foo).returns(T.nilable(T.proc.bind(Foo).returns(Integer))) } # e
  def foo(a, *r)
    1
  end
end
