# typed: true
class A
  # @final
  #: [U, T] (?::Foo[Foo, ((Hash | U | T::Array))], *singleton(T::Array) Foo, a: (untyped & foo_bar__baz[T::Array, (:"a b" | :"a b"), []] & ^(skip, return b, b: T, class: T::Array) { () -> void } -> Integer?), **class if) -> void
  private def foo=(a, k:); end
end
