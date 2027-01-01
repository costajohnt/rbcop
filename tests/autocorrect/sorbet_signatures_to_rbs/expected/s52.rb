# typed: true
class A
  # @without_runtime
#: (Foo::Bar, (^[self: Foo] -> Integer)?, k: Foo::Bar, **U kr) -> void
  def self.foo(a, b, k:, **kr)
    1
  end
end
