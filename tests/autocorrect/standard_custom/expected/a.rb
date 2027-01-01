# frozen_string_literal: true

items.each { |item| item / 5 }
items.each { |item| item / 5 }
items.each do |item|
  item / 5
end
items.each do |item| item / 5
end
items.each do
  |item| item / 5 end
foo { }
foo { |x| x }
foo { ;}
foo { 1 } if bar
föö { |ä| ä }
loop { break }
x = foo { 1 }
foo { |x| x }.bar { |y| y }
foo { bar { 1 } }
foo { bar { 1 } }

# Arguments without parentheses: the block binds to the outer call.
puts [1, 2].map do |x| x end
foo bar do |x| x end
foo bar, baz do |x| x end
foo.bar baz do 1 end
foo bar { baz { 1 } }
foo bar do baz { 1 } end
foo(bar) { |x| x }
foo(bar { |x| x })
foo x.y(z { 1 })
foo (x.y { 1 }).z
foo x.y { 1 }.z do 2 end
foo bar.baz do |x| x end.qux

# Lambdas and procs.
-> { 1 }
->(x) { x }
lambda { |x| x }
proc { }
foo -> do 1 end
foo x, -> do 1 end
foo(-> { 1 })
foo a: -> do 1 end
foo a: 1, b: -> do 1 end
foo(a: -> { 1 })
foo x, { a: -> { 1 } }
foo x, **y, a: -> do 1 end
foo -> do 1 end => 1
foo x.y -> do 1 end
foo (-> { 1 }).call
foo (-> { 1 })

# No on_csend, no on_numblock, no on_itblock.
foo&.bar { |x| x }
foo&.bar baz do |x| x end
foo&.bar -> { 1 }
foo.bar x&.y -> { 1 }
foo.each do _1 end
foo.each do it end
foo -> do _1 end
foo bar, -> do it end

# Operators and assignments.
a.b = c { 1 }
a.b = c d do 1 end
a + b { 1 }
a << -> { 1 }
a[-> { 1 }]
a[0] = -> { 1 }
a == -> { 1 }
a.b -> do 1 end
!foo { 1 }
not foo { 1 }

# super, yield and friends.
def m(a)
  super { |x| x }
  super a do |x| x end
  super(a) { |x| x }
  super a, -> { 1 }
  yield -> { 1 }
  return foo { 1 }
end
defined?(foo { 1 })
foo(&blk)
foo a, &blk
while x do y end
for a in b do c end
