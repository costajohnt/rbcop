# typed: true
class A
  # @without_runtime
#: [U, V] (
#|   top,
#|   singleton(Foo),
#|   *Foo::Bar,
#|   k: Array[Integer]
#| ) -> Array[Integer]
  def foo(a, b, *r, k:); end
end
