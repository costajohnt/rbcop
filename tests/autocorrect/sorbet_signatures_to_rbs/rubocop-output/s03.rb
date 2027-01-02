# typed: true
sig { params(a: T.anything, l: T.class_of(Foo)).returns(Foo::Bar) } # e
def self.foo(a, l: 1)
  1
end
