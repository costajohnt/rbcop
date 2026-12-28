# typed: true
class A
  sig do
    bind(Foo)
      .type_parameters(:U, :V)
      .params(r: {a: Integer, "b" => String}, l: T.proc.params(x: Integer).void, blk: [Integer, String])
      .returns(T.anything)
  end
  def foo(*r, l: 1, &blk); end
end
