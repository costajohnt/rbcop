# typed: true
class A
  #: ((:"a ?b"), Array, b: String a, **top) -> void
  def method_added(a, b, k:, &blk); end
end
