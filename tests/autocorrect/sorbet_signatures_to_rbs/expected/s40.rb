# typed: true
class A
  sig { bind(Foo).type_parameters(:U, :V).params(a: T.class_of(Foo)[Bar], b: String, l: T.nilable(String), kr: foo).returns(T.nilable(String)) }
  def self.foo(a, b, l: 1, **kr)
    1
  end
end
