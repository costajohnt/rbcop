# typed: true
class A
  # @final
  ::T::Sig::WithoutRuntime.sig(:final) { returns({}) }
  def method_added(a, k:, &blk); end
end
