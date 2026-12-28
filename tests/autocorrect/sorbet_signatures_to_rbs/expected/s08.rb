# typed: true
class A
  #: (bot, (A & B)) { (Integer | String) } -> (^[self: Foo] -> Integer)?
  def foo(a, b, &blk); end
end
