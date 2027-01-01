# typed: true
sig { params(a: T.nilable(T.proc.bind(Foo).returns(Integer)), b: T.any(Integer, String)).returns({a: Integer, "b" => String}) } # e
def self.foo(a, b)
  1
end
