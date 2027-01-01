# typed: true
sig { type_parameters(:U).bind(Foo).params(a: T::Class[Foo], blk: T.class_of(Foo)[Bar]).returns(T::Class[Foo]) } # e
def self.foo(a, &blk)
  1
end
