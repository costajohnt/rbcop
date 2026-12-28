# typed: true
class A
  ::T::Sig::WithoutRuntime.sig { params(a: Symbol, b: Array, b: String, blk: ::T.anything).void }
  def method_added(a, b, k:, &blk); end
end
