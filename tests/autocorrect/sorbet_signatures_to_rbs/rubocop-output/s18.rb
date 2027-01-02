# typed: true
class A
  sig do
    bind(Foo)
      .type_parameters(:U)
      .params(x: {a: Integer, "b" => String})
      .void
  end
  attr_reader :x
end
