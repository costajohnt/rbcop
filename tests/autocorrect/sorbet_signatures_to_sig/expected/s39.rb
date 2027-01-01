# typed: true
class A
  # @override(allow_incompatible: :visibility)
  #: (singleton(Set)[([skip, untyped] | Foo)],
  #| untyped,
  #| ?^(e: ^-> void, Integer,
  #| Integer, ?e: [TrueClass,
  #| { b: untyped }, singleton(Array)[Foo::_Each]]) -> void, **::Array[_Each??]) -> void
  private def self.foo(a, b); end
end
