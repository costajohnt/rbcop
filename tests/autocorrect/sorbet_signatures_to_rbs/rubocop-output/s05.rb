# typed: true
class A
  T::Sig::WithoutRuntime.sig do
    type_parameters(:U, :V)
      .params(a: T.anything, b: T.class_of(Foo), r: Foo::Bar, k: T::Array[Integer])
      .returns(T::Array[Integer])
  end
  def foo(a, b, *r, k:); end
end
