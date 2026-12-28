# typed: true
T::Sig::WithoutRuntime.sig { type_parameters(:U).params(a: T.nilable(T.proc.bind(Foo).returns(Integer)), b: T.class_of(Foo), blk: T.attached_class).returns(T.proc.params(x: Integer).void) }
def self.foo(a, b, &blk)
  1
end
