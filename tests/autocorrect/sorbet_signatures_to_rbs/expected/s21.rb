# typed: true
sig { overridable.on_failure(:raise).params(a: T.class_of(Foo)[Bar], b: T.class_of(Foo)[Bar], k: T.class_of(Foo)[Bar], kr: "a" => Integer).returns(T::Class[Foo]) }; self.sig do
  type_parameters(:U, :V)
    .params(a: {a: Integer, "b" => String}, b: [Integer, String], k: T.anything, kr: T::Array[Integer])
    .void
end
def self.foo(a, b, k:, **kr); end
