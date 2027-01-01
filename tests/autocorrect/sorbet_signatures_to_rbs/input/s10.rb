# typed: true
T::Sig.sig { params(a: {a: Integer, "b" => String}, l: [Integer, String], blk: NilClass).returns(T.anything) }
def self.foo(a, l: 1, &blk)
  1
end
