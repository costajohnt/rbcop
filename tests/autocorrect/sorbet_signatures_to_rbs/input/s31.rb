# typed: true
sig(:final) { params(a: T::Class[Foo], k: foo, l: T.untyped).returns(T.all(A, B)) }
def foo(a, k:, l: 1)
  1
end
