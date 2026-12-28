# typed: true
class A
  # @without_runtime
#: (
#|   NilClass,
#|   Enumerable[E]
#| ) -> void
  def self.foo(a, b, &blk); end
end
