a.each do |f|
  g f rescue nil
end
a.each do |f|
  g(f) rescue nil
  h
end
a.each do |f|
  (g f rescue nil)
end
a.each do |f|
  g f
rescue
  nil
end
a.each do |f|
  g f
end

h.each { |a| foo(a) }
h.each { |a,| bar(a) }
i.each { |a,| foo(a) }
i.each { |a| bar(a) }
j.each { |a, b| foo(a) }
j.each { |a, b,| bar(a) }
k.each { |a,| foo(a) }
k.each { |a,| bar(a) }
l.each { |a| foo(a) }
l.each { |a, b| bar(a) }
m.each { |a; b| foo(a) }
m.each { |a; b| bar(a) }
m.each { |a; c| bar(a) }
n.each { |a,| foo(a) }
n.each { |a, *| bar(a) }
o.each { || foo }
o.each { bar }
p.each { |a, | foo(a) }
p.each { |a| bar(a) }
