# typed: true
self.sig do
  params(l: T.anything, kr: T.proc.params(x: Integer).void, blk: T.self_type)
    .void
end
#: (?l: untyped, **untyped kr) ?{ (?) -> untyped } -> untyped
def foo(l: 1, **kr, &blk)
  1
end
