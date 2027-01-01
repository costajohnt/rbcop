# typed: true
T::Sig::WithoutRuntime.sig { override(allow_incompatible: :visibility).bind(Foo).params(a: T.nilable(String), b: T::Class[Foo]).returns(T.class_of(Foo)[Bar]) }
def foo(a, b)
  1
end
