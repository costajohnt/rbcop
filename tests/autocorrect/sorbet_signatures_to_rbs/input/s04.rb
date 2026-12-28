# typed: true
class A
  sig { overridable.type_parameters(:U, :V).params(a: ::T::Hash[Symbol, T.untyped], b: String, l: NilClass).returns(Integer) } # e
  def self.foo(a, b, l: 1); end
end
