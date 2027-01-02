# typed: true
sig(:final) { type_parameters(:U, :V).void.params(a: T.proc.params(x: Integer).void, b: Foo::Bar, k: T.attached_class, kr: "a" => Integer, blk: {a: Integer, "b" => String}) } # e
def foo(a, b, k:, **kr, &blk)
  1
end
