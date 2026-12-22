# Construct matrices: small Ruby files that put Prism-specific nodes in every context, where rbcop's
# view of the tree and the parser gem's differ most (scripts/check-variants.sh).
# usage: ruby scripts/fuzz/matrix.rb <out-dir>
#   calls:  receivers x accessors x contexts that write to or use the call (`a&.b ||= 1`, `rescue => a.b`)
#   match:  regexp literals x right-hand sides x contexts of `=~`
#   single: one construct per entry
# Combinations Prism rejects are left out.
require 'prism'
require 'fileutils'

out = ARGV[0] || abort('usage: matrix.rb <out-dir>')

RECEIVERS = [
  'self', 'Foo', 'foo', 'foo.bar', 'foo&.bar', '@a', 'x', '::Foo::Bar', '(foo)', 'foo.bar(1)',
  'foo { |a| a }', '[1]', '"s"', 'foo[0]', 'super', 'ENV', 'Time.now', 'params', '$stdout', 'foo.first',
  'foo.map { |a| a.b }', 'foo.to_s', '!foo', '-> { 1 }'
].freeze
ACCESSORS = ['.err', '&.err', '::err', '[0]', '[:a, 1]', '[]', ' . err', '&.[](0)', '.Err', '::ERR'].freeze
CALL_CONTEXTS = [
  '%s += 1', '%s ||= 1', '%s &&= nil', '%s = 1', '%s, b = 1, 2', 'b, (%s, *c) = z', '*%s, d = z',
  'for %s in y do z end', 'for a, %s in y do z end', 'begin; w; rescue => %s; 1; end',
  'begin; w; rescue Foo, Bar => %s then 2 end', '(%s += 1).foo', 'p((%s ||= 1))', 'if %s ||= 1 then q end',
  'q while %s += 1', '%s = if a then b else c end', '%s = [1, 2,]', '%s ||= begin; 1; end', '%s += foo 1, 2',
  '%s = %s'
].freeze

REGEXPS = ['/a/', '/(a)/', '/(?<v>a)/', '/a#{b}/', '%r{a}i'].freeze
OPERANDS = [
  'foo', 'foo.to_s', '$1', '(z = b)', "ENV['P']", "'s'", '"#{q}"', 'foo&.bar', 'foo { |a| a }', '(b)', 'b.c 1',
  'nil', 'self.x', 'foo.bar(1)', 'x[0]', '!b', 'params[:a]', '[1, 2].first', 'b.to_s.to_s', '(not(b))'
].freeze
MATCH_CONTEXTS = [
  '%s', 'z = %s', 'y if %s', 'y unless %s', 'if %s then 1 else 2 end', '%s ? 1 : 2', '!(%s)', '(%s)', 'not %s',
  '%s && y', 'y || %s', 'y while %s', "case\nwhen %s then 1\nend", 'foo(%s)', '[%s, 1]', 'return %s',
  '%s and next', "def m\n  if %s\n    y\n    w\n  end\nend", "def ok?\n  %s\nend", 'foo { %s }',
  'if !(%s) then y end', 'x.select { |e| %s }', "if y && %s\n  if %s\n    w\n  end\nend",
  "if %s\n  $1\nend", '(%s) == true', '%s; $1; $2', 'x = %s ? true : false', "a if %s\nb if %s"
].freeze

# Entries are separated by a line of three dashes.
SINGLE = <<'RUBY'.split("\n---\n")
foo { |a| bar rescue nil }
---
foo do |a|
  bar rescue baz
end
---
def m = foo rescue nil
---
x = (foo rescue nil)
---
case x
in [0,] then 1
in [a, *] | nil then 2
in {a:, **nil} then 3
in Foo(1,) then 4
in ^(1 + 2) then 5
in ^@a then 6
in Foo[] then 7
in {"a": 1} then 8
in "#{x}": then 9
in ..5 then 10
in a if a then 11
in a unless a then 12
end
---
x => {a:, b: [c, *]}
---
x in [a,]
---
if x in {a: 1} then y end
---
return()
---
def m; return(); end
---
def m; return (); end
---
def m; return (1), 2; end
---
foo { next() }
---
loop { break() }
---
loop { break(1) }
---
def m; yield(); end
---
def m; super(); end
---
(not(true)).foo
---
not(x)
---
not()
---
(not x)
---
foo(not(x))
---
x = %s()
---
x = :""
---
x = :"#{1}"
---
x = {"": 1, "a-b": 2, 'c': 3, d: 4}
---
/(?<a>a)(?(<a>)b|c)/ =~ foo
---
foo =~ /(a)(?(1)b|c)/ && $2
---
/a/ =~ $1
---
if /(?<a>x)/ =~ y then foo(a) end
---
BEGIN { foo }
---
END { foo }
---
defined?(foo) && defined? bar
---
alias $new $old
---
undef foo, :bar, :"a b"
---
p(*, **, &)
---
def m(*, **, &) = p(*, **, &)
---
def m(...) = p(...)
---
def m((a, b), c = (1; 2), *d, e, f:, g: 1, **h, &i) = p(a)
---
->(a; b, c) { b = a }
---
foo { |a; b| b = a }
---
foo { |a,| a }
---
foo { |(a, b), *| a }
---
foo { |a = 1, (b, c)| a }
---
foo { it + 1 }
---
foo { _1 + _2 }
---
-> { it }
---
while (a = b) do c end
---
begin; a; end while b
---
begin; a; end until b
---
a = b = c = 1
---
a, b = *c, d
---
a = *b
---
a, = b
---
(a, b), c = d
---
puts <<~A, <<~'B'
  a #{b}
A
  c
B
---
foo(<<~A.strip) do |x|
  a
A
  x
end
---
"a" "b" 'c'
---
"a#{}b"
---
"#@a #$b #@@c"
---
%w[a #{b}] + %W[a #{b} c#{d}]
---
%i[a b] + %I[a #{b}]
---
?a + "\u{1F600 1F601}"
---
1r + 2i + 3ri + 0b1_0 + 0o7 + 0xF + 1e3
---
-1.abs + -a.abs + +a + ~a + !a
---
(-1) ** 2
---
a ? b : c ? d : e
---
a&.b&.c = 1
---
a.b = c, d
---
a[1] = b, c
---
a.()
---
a::b
---
a::B()
---
A::B ||= 1
---
::A = 1
---
self.class::B = 1
---
class << self; self; end
---
class A < Struct.new(:a); end
---
class A::B; end
---
class ::A < (b; c); end
---
module A; module_function; def b; end; end
---
def self.a = 1
---
def (a).b; end
---
def a.b=(c); end
---
def ==(other) = true
---
def `(x) = x
---
private def a; end
---
begin; a; rescue; b; else; c; ensure; d; end
---
begin; a; rescue *B, C => e; b; end
---
def m; a; rescue; retry; end
---
foo do a; rescue; b; ensure; c end
---
foo do a; ensure; end
---
a if b unless c
---
if a; elsif b; else; end
---
unless a then b else c end
---
case; when a then b; end
---
case a when 1, *b then c else end
---
a and b or not c
---
a && b || c && !d
---
!(a == b)
---
a..b
---
(a..)
---
(..a).b
---
a...b if a...b
---
if (a == 1)..(b == 2) then c end
---
if /a/ then b end
---
__FILE__ == $0
---
__method__; __LINE__; __ENCODING__; __dir__
---
{a => b, **c, d:, "e" => 1}
---
foo a: 1, **b, &c
---
foo [a: 1], {b: 2}
---
foo({}) { }
---
foo [], {}
---
a.b c do d end
---
a b { c }
---
a.b(c) { |d| next d if e; break }
---
lambda(&a)
---
proc { |a| return }
---
a <<= 1; b **= 2; c %= 3; d ||= 4
---
@@a ||= 1; $b &&= 2; @c += 3; D ||= 4
---
`ls #{a}`
---
%x(ls)
---
/a#{b}c/mixo
---
/#{a}/o.match?(b)
---
a =~ b; a !~ b; a <=> b; a === b
---
redo while a
---
a; ;b
---
;;
RUBY

def write(dir, name, entries, per_file)
  entries.each_slice(per_file).with_index do |group, i|
    File.write(File.join(dir, format('%s%04d.rb', name, i)), "#{group.join("\n")}\n")
  end
end

def valid(entries) = entries.select { Prism.parse_success?("x = 1\nwhile x do\n#{_1}\nend") }

FileUtils.mkdir_p(out)
calls = RECEIVERS.product(ACCESSORS, CALL_CONTEXTS).map { |r, a, c| c.gsub('%s') { r + a } }
match = REGEXPS.product(OPERANDS, MATCH_CONTEXTS).map { |r, o, c| c.gsub('%s') { "#{r} =~ #{o}" } }
write(out, 'calls', valid(calls), 6)
write(out, 'match', valid(match).map { "def zz\n#{_1}\nend" }, 4)
write(out, 'single', SINGLE, 1)
puts "#{Dir[File.join(out, '*.rb')].size} files"
