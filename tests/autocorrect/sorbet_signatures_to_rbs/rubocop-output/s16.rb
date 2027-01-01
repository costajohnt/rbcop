# typed: true
sig { params(k: T.untyped, blk: T::Class[Foo]).returns(T.type_parameter(:U)) } # e
def foo(k:, &blk)
  1
end
