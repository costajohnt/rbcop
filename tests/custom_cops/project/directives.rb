# frozen_string_literal: true

pp 1 # rubocop:disable Lint
pp 2 # rubocop:disable Lint/NoPp
pp 3 # rubocop:disable NoPp
pp 4 # rubocop:disable all
pp 5 # rubocop:disable Style/NoPp
puts 6 # rubocop:disable Lint/NoPp
puts 7 # rubocop:disable Lint
puts 8 # rubocop:disable Style/NoTap
puts 9 # rubocop:disable Lint/NoPp, Lint/Void
record.touch # rubocop:disable Rails
record.touch # rubocop:disable Rails/NoTouch
puts 10 # rubocop:disable Rails/NoTouch
# rubocop:disable Lint
pp 11
# rubocop:enable Lint
pp 12
# rubocop:disable Lint/NoPp
pp 13
# rubocop:enable Lint/NoPp
# rubocop:push -Lint
pp 14
# rubocop:pop
# rubocop:enable-next Style/NoTap
[15].tap { |x| x }
# rubocop:disable Lint/NoPpp
pp 16
