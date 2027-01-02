# typed: true
class A
  # @without_runtime
  # @private
  #: [U < { "\n\x41\101\u00e9\q" => Integer, foo?: Foo::Bar }] (String, ?e: ^({ Foo: T::Array[true, _Each, ::Foo], 1 => untyped?, nil => Array[Integer, Integer, untyped] }, T::Array Foo) -> untyped?, **{  }) -> my_alias[(::Foo & Set & U)]?
  # @final
  #: -> {  }
  def method_added(a, k:, &blk); end
end
