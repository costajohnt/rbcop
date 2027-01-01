# Does a safe `-a` break working code? Risky expressions, nested in each other and placed where a rewrite
# easily goes wrong (default values, `return`, `if not`, ...), corrected by both tools with the default cops.
# usage: RUBOCOP=... RBENV_VERSION=4.0.6 rbenv exec ruby scripts/fuzz/broken.rb <out-dir> [sample-size] [rng-seed]
# env: RBCOP (default target/release/rbcop)
# Fails when rbcop's result no longer parses and RuboCop's does, or when the two are different code. rbcop's
# doubled parentheses around `/re/ =~ x` (docs/known-gaps.md) are not a difference.
# Without a sample size every combination runs (about 43,000 files, 5 minutes on 6 cores).
require 'etc'
require 'fileutils'
require 'open3'
require 'prism'
require 'shellwords'

RUBOCOP = Shellwords.split(ENV.fetch('RUBOCOP', 'rubocop'))
out = File.expand_path(ARGV[0] || abort('usage: broken.rb <out-dir> [sample-size] [rng-seed]'))
bin = File.expand_path(ENV.fetch('RBCOP', File.join(__dir__, '../../target/release/rbcop')))

def parse(source) = Prism.parse(source, version: '3.4.0')

# What a node keeps in its flags and the code depends on: `x&.b`, `1...2`, `begin ... end while x`, /a/i.
FLAGS = %i[safe_navigation? exclude_end? begin_modifier? ignore_case? extended? multi_line? once?].freeze

# The tree without locations, so two layouts of one program are equal.
def tree(node)
  case node
  when Prism::Location then nil
  when Prism::Node
    fields = node.deconstruct_keys(nil).reject { |k, _| k.end_with?('_loc', 'location', 'flags', 'node_id') }
    [node.class.name, FLAGS.select { node.respond_to?(_1) && node.public_send(_1) }, fields.map { |k, v| [k, tree(v)] }]
  when Array then node.map { tree(_1) }
  else node
  end
end

ATOMS = [
  'x', 'a.b', 'foo', 'foo(x)', 'foo x', '/a/ =~ x', '/a/ =~ (x)', '/(?<n>a)/ =~ x', 'x =~ /a/', 'x == a', 'x != a',
  'x && a', 'x and a', 'x || a', 'not x', '!x', '!!x', 'x ? a : b', '-x', 'x&.b', 'x.nil?', 'x..a', '->(i) { i }',
  'lambda { |i| i }', 'proc { x }', 'a.map { |i| i.to_s }', 'a.map do |i| i.to_s end', 'x += 1', 'x = a',
  'defined?(x)', 'x.is_a?(Foo)', '"a#{x}"', "'a' + x", ':"a b"', '%w[a b]', '[x, *a]', '{ a: x }', '{ :a => x }',
  'super', 'yield', 'self.foo', 'x[0]', 'x[0] = a', 'x.y = a', 'x if a', 'x unless a', 'x rescue a', 'x in a', 'x.()',
  '::Foo', 'Foo::Bar', 'x.!', 'a.select { |i| i }.first', 'x.to_s.to_sym', 'x.length == 0', 'format("%d", x)',
  'x.then { _1 }', '1_000', '0x1F', 'nil'
].freeze
WRAPPERS = [
  '@', '(@)', '((@))', 'begin @ end', "begin\n    @\n  end", 'begin @ rescue nil end', "begin\n    @ rescue nil\n  end",
  'not @', 'not(@)', 'not (@)', '!(@)', '!@', '(@ rescue nil)', '@ && b', 'b || (@)', '(@) ? 1 : 2', '[@]', 'foo(@)',
  'foo @', '(@).foo', '(@)&.foo', '-> { @ }', '"#{@}"', '(@; b)', "begin\n    @\n  rescue Foo\n    nil\n  end",
  'if x then @ else b end', '{ k: (@) }', '*(@)', 'self.class.foo((@))', '(y = @)'
].freeze
# The body of `def m(x, a, b)`, except the ones that are a whole file.
BODIES = [
  "if x\n    return @\n  end\n  :fell", "return @ if x\n\n  :fell", '[@, 2]', '{ k: @, l: 2 }',
  "if not @\n    1\n  else\n    2\n  end", 'foo if @', 'foo unless @', 'foo while @', 'foo(@, 1)', 'foo @', "y = @\n  y",
  '@y ||= @', "y, z = @, 1\n  y + z", 'a || @', 'x ? @ : b', '(@).foo', '"p#{@}q"', 'a.map { |i| next @ if i }',
  'a.each { |i| break @ if i }', "foo do\n    @\n  end", "case @\n  when 1 then 2\n  end",
  '[1, @] # rubocop:disable Style/RescueModifier'
].freeze
CONTEXTS = [
  "def m(a = @)\n  a\nend\n", "def m(a: @)\n  a\nend\n", "def m(x, a, b) = @\n",
  # A second `begin` changes which corrections share a pass.
  "def m(x, a, b)\n  yield @\nend\n\ndef n\n  @n ||= begin\n    q rescue {}\n  end\nend\n",
  *BODIES.map { "def m(x, a, b)\n  #{_1}\nend\n" }
].freeze

# `@` is the hole; an instance variable is not (`@y`, `@n`).
fill = ->(template, code) { template.gsub(/@(?!\w)/) { code } }
files = ATOMS.product(WRAPPERS).flat_map { |a, w| CONTEXTS.map { |c| fill.(c, fill.(w, a)) } }.uniq
files = files.sample(Integer(ARGV[1]), random: Random.new(Integer(ARGV[2] || 1))) if ARGV[1]
files.select! { parse(_1).success? }

FileUtils.rm_rf(out)
FileUtils.mkdir_p(out)
File.write(File.join(out, 'config.yml'), "AllCops:\n  TargetRubyVersion: 3.4\n  NewCops: disable\n  SuggestExtensions: false\n")
shards = Etc.nprocessors
name = ->(i) { File.join((i % shards).to_s, format('f%05d.rb', i)) }
%w[rubocop rbcop].each do |side|
  shards.times { FileUtils.mkdir_p(File.join(out, side, _1.to_s)) }
  files.each_with_index { |s, i| File.write(File.join(out, side, name.(i)), s) }
end
args = ['--cache', 'false', '-a', '-c', File.join(out, 'config.yml'), '-f', 'q', '.']
correct = lambda do |cmd, dir|
  _, err, status = Open3.capture3({ 'RBCOP_FALLBACK' => '0' }, *cmd, *args, chdir: File.join(out, dir))
  # 2 also means "a cop raised an error": the files are compared all the same, unless none was corrected.
  abort "broken: #{cmd.first} died in #{dir}: #{err.lines.last}" if status.exitstatus.nil? || status.exitstatus > 2
end
runs = Array.new(shards) { |i| Thread.new { correct.(RUBOCOP, "rubocop/#{i}") } }
runs << Thread.new { correct.([bin], 'rbcop') }
runs.each(&:join)

corrected = 0
bad = files.each_with_index.filter_map do |source, i|
  a, b = %w[rubocop rbcop].map { File.read(File.join(out, _1, name.(i))) }
  corrected += 1 if a != source
  next if a == b

  pa, pb = parse(a), parse(b)
  next unless pa.success?

  same = pb.success? && (tree(pa.value) == tree(pb.value) || (b.match?(%r{!\(.*/ =~ }) && a.delete('()') == b.delete('()')))
  "#{pb.success? ? 'different code' : 'broken'}: #{name.(i)}\n#{source}-- rubocop\n#{a}-- rbcop\n#{b}" unless same
end
abort 'broken: RuboCop corrected nothing: nothing to compare' if corrected.zero?
puts bad.first(10)
puts "broken: #{files.size} files, bad #{bad.size}"
exit bad.empty?
