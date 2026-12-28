# typed: true
class A
  # @without_runtime
  ::T::Sig::WithoutRuntime.sig { params(a: ::T.proc.params(arg0: Ea[::T.nilable(MyAlias), ::T.nilable(Enumerator::Lazy)], arg1: ::T.nilable(Foo[String, MyAlias, Integer]), type: Return, in: Foo::MyAlias).void, b: ::T.untyped).void }
  def foo=(a, b); end
end
