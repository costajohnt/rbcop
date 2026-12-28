# typed: true
class A
  # @overridable
#: [U, V] (::T::Hash[Symbol, untyped], String, ?l: NilClass) -> Integer # e
  def self.foo(a, b, l: 1); end
end
