# typed: true
# @without_runtime
# @override
#: (
#|   ?l: Array[Integer]
#| ) -> void
 #: (?l: (^[self: Foo] -> Integer)?) -> (A & B) # e
def foo(l: 1)
  1
end
