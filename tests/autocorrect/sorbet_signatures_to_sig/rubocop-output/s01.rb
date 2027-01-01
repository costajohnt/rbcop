# typed: true
class A
  # @override
  #: [U, U] (?) -> void
  def foo=(a, *r, &); end
end
