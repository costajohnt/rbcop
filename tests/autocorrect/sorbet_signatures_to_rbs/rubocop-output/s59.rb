# typed: true
class A
  sig { params(a: ::T::Hash[Symbol, T.untyped], r: T.type_parameter(:U), l: T.type_parameter(:U), kr: T.any(Integer, String)).void } # e
  def foo(a, *r, l: 1, **kr); end
end
