# typed: true
class A
  #: (::T::Hash[Symbol, untyped], *U, ?l: U, **(Integer | String) kr) -> void # e
  def foo(a, *r, l: 1, **kr); end
end
