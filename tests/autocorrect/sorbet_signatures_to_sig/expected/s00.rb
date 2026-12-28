# typed: true
class A
  # @without_runtime
  #: { end: 'b', :a => singleton(Array), 1 => ^() -> void?? }
  attr_reader :x
end
