# typed: true
class A
  # @final
  ::T::Sig::WithoutRuntime.sig(:final) { type_parameters(:T).params(a: Skip, b: Ea, void: ::T.nilable(Integer), type: ::T.proc.params(e: Integer).returns({ void: ::T.untyped })).returns(::T.nilable(Skip)) }
  private def method_added(a, b, *r); end
end
