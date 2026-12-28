# typed: true
# @without_runtime
#: [U] ((^[self: Foo] -> Integer)?, singleton(Foo)) { instance } -> ^(Integer x) -> void
def self.foo(a, b, &blk)
  1
end
