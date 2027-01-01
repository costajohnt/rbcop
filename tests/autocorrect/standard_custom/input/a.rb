# frozen_string_literal: true

items.each do |item| item / 5 end
items.each { |item| item / 5 }
items.each do |item|
  item / 5
end
items.each do |item| item / 5
end
items.each do
  |item| item / 5 end
foo do end
foo do|x| x end
foo do;end
foo do 1 end if bar
föö do |ä| ä end
loop do break end
x = foo do 1 end
foo do |x| x end.bar do |y| y end
foo { bar do 1 end }
foo do bar do 1 end end

# Arguments without parentheses: the block binds to the outer call.
puts [1, 2].map do |x| x end
foo bar do |x| x end
foo bar, baz do |x| x end
foo.bar baz do 1 end
foo bar { baz do 1 end }
foo bar do baz do 1 end end
foo(bar) do |x| x end
foo(bar do |x| x end)
foo x.y(z do 1 end)
foo (x.y do 1 end).z
foo x.y { 1 }.z do 2 end
foo bar.baz do |x| x end.qux

# Lambdas and procs.
-> do 1 end
->(x) do x end
lambda do |x| x end
proc do end
foo -> do 1 end
foo x, -> do 1 end
foo(-> do 1 end)
foo a: -> do 1 end
foo a: 1, b: -> do 1 end
foo(a: -> do 1 end)
foo x, { a: -> do 1 end }
foo x, **y, a: -> do 1 end
foo -> do 1 end => 1
foo x.y -> do 1 end
foo (-> do 1 end).call
foo (-> do 1 end)

# No on_csend, no on_numblock, no on_itblock.
foo&.bar do |x| x end
foo&.bar baz do |x| x end
foo&.bar -> do 1 end
foo.bar x&.y -> do 1 end
foo.each do _1 end
foo.each do it end
foo -> do _1 end
foo bar, -> do it end

# Operators and assignments.
a.b = c do 1 end
a.b = c d do 1 end
a + b do 1 end
a << -> do 1 end
a[-> do 1 end]
a[0] = -> do 1 end
a == -> do 1 end
a.b -> do 1 end
!foo do 1 end
not foo do 1 end

# super, yield and friends.
def m(a)
  super do |x| x end
  super a do |x| x end
  super(a) do |x| x end
  super a, -> do 1 end
  yield -> do 1 end
  return foo do 1 end
end
defined?(foo do 1 end)
foo(&blk)
foo a, &blk
while x do y end
for a in b do c end
