# typed: true
class A
  ::T::Sig::WithoutRuntime.sig { abstract.override(allow_incompatible: :visibility).params(a: T.class_of(Foo)[Bar], b: T.attached_class).returns(T::Class[Foo]) }
  puts 1
  sig do
    type_parameters(:U, :V)
      .override(allow_incompatible: true)
      .params(a: T::Array[Integer], b: Integer)
      .void
  end
  def foo(a, b, l: 1); end
end
