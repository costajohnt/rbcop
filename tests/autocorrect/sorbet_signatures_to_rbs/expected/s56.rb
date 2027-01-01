# typed: true
class A
  #: [U, V] (
#|   *{a: Integer, "b" => String},
#|   ?l: ^(Integer x) -> void
#| ) { [Integer, String] } -> top
  def foo(*r, l: 1, &blk); end
end
