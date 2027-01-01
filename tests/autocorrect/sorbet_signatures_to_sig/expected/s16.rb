# typed: true
class A
  # @private
  sig { returns(::T.nilable({ "\nAAé\u0000q" => NilClass[Integer] })) }
  attr_reader :x
end
