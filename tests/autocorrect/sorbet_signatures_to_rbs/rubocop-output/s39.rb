# typed: true
class A
  ::T::Sig::WithoutRuntime.sig { params(a: ::T::Hash[Symbol, T.untyped], b: T.noreturn, kr: T.attached_class, blk: foo).void }
  def foo(a, b, **kr, &blk)
    1
  end
end
