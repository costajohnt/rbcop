# encoding: ascii-8bit
puts "ãÿ a", 1
x.dig('cafÃ© é')
puts 'cafÃ©', "b"
puts 'ã' if !x # rubocop:disable Style/NegatedIf -- café
