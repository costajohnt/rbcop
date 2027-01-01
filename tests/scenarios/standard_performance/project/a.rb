# frozen_string_literal: true

x = [3, 1].sort.first
y = 'abc'.gsub('a', 'b')
z = [1, 2].select { |i| i > 1 }.first
puts 'abc'.casecmp('ABC').zero?
w = %w[a b].map { |s| [s, s.upcase] }.flatten(1)
puts Concurrent.monotonic_time
puts 'abc' =~ /\Aab/ ? 1 : 2
puts [1, 2].reverse.each { |i| puts i }
puts({ a: 1 }.keys.include?(:a))
puts 'a' + 'b' + x.to_s
puts [1, 2].map { |i| i * 2 }.sum
puts x, y, z, w
# rubocop:disable Performance/StringReplacement
puts 'abc'.gsub('a', 'b')
# rubocop:enable Performance/StringReplacement
puts 'abc'.gsub('a', 'b') # rubocop:disable Performance/Casecmp
