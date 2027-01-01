# typed: true
class A
  # @override(allow_incompatible: true)
  # @overridable
  #: -> (top)
  #| x
  def self.foo(a, l: 1, **nil); end
end
