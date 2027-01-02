# typed: true
class A
  sig { bind(Foo).checked(:never).params(a: T.noreturn, b: T.all(A, B), blk: T.any(Integer, String)).returns(T.nilable(T.proc.bind(Foo).returns(Integer))) }
  def foo(a, b, &blk); end
end
