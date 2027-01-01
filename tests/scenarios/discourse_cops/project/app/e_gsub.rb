# frozen_string_literal: true
a.gsub(/x/, b)
a.gsub!(/x/, "a#{b}")
a.sub(/x/, "a" "b")
a.sub(/x/, "a" "b#{c}")
a.sub!(/x/, "a
b")
a.gsub(/x/, B::C)
a.gsub(/x/, "a" => b)
a.gsub(/x/, { "a" => b })
a.gsub(/x/, &b)
a.gsub(/x/, 1)
a.gsub(/x/, -1.5)
a.gsub(/x/, 2r)
a.gsub(/x/, 3i)
a.gsub(/x/, :a)
a.gsub(/x/, :"a#{b}")
a.gsub(/x/, true)
a.gsub(/x/, nil)
a.gsub(/x/, self)
a.gsub(/x/, [1])
a.gsub(/x/, ("a"))
a.gsub(/x/, __FILE__)
a.gsub(/x/, __LINE__)
a.gsub(/x/, __ENCODING__)
a.gsub(/x/, <<~X)
  one
  two
X
a.gsub(/x/, <<~X)
  one #{b}
X
a.gsub(/x/, `ls`)
a.gsub(/x/, ?a)
a.gsub(/x/, "")
a.gsub(/x/, %q())
a.gsub(/x/, "#{}")
a&.gsub(/x/, b)
gsub(/x/, b)
a.gsub(/x/, b, c)
a.gsub(*x, b)
a.gsub(/x/, *b)
a.gsub(/x/, b) { 1 }
a.gsub(/x/, foo { 1 })
a.gsub(/x/, -> { 1 })
a.gsub(/x/, b ? c : d)
a.gsub(/x/, b.to_s.gsub(/y/, z))
a.gsub(/x/, "\\\\1")
a.gsub /x/, b
a.gsub(/x/, @b)
a.gsub(/x/, "a" \
  "b")
a.gsub(/x/, - 1)
a.gsub(/x/, "\n" "#{b}")
a.gsub(/x/, 'a
b')
a.gsub(/x/, :"")
