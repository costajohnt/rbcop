# typed: true
class A
  sig { returns(::T.any(U, Integer)) }
  attr_reader :x, :y
end
