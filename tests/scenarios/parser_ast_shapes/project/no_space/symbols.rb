x = %s()
y = [%s(), %s(a)]
z = :""
w = :"a\
b"
v = %s(a
b)
{ "": 1, 'a': 2 }
{ 'a': 2, 'b-c': 3 }

class A
  attr_reader :"", :b
  attr_reader ""
  attr :""
  attr_accessor :""
  attr_reader :"a\
b"
  define_method(:"") { 1 }
  alias_method :"", :b
  attr_reader :Foo, :bar
end
Struct.new(:"", :Bar)
