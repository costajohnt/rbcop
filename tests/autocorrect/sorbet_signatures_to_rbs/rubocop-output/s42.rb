# typed: true
class A
  sig { params(l: T::Array[Integer]).void } # e
  def self.foo(l: 1)
    1
  end
end
