# frozen_string_literal: true

# The comparisons of parity.sh, on what it leaves in <work>/<run>.<rubocop|rbcop>.{json,emacs,err,status},
# where <run> is lint, correct-a or correct-A.
# usage: compare.rb files <work>            the files with an offense on either side
#        compare.rb report <work> <cop,...> the per-cop table; exit 1 on a difference, 2 on no report

require 'json'

# Whatever the locale (LC_ALL=C reads files as US-ASCII).
Encoding.default_external = Encoding::UTF_8

mode, WORK, cops = ARGV
SIDES = %w[rubocop rbcop].freeze

def status(run, side) = File.read("#{WORK}/#{run}.#{side}.status").to_i

def json(run, side)
  @json ||= {}
  @json[[run, side]] ||= JSON.parse(File.read("#{WORK}/#{run}.#{side}.json"))
rescue JSON::ParserError, Errno::ENOENT
  warn "parity: #{side} wrote no report (exit status #{status(run, side)}):", File.read("#{WORK}/#{run}.#{side}.err")
  exit 2
end

# [cop, what identifies the offense] for every offense; the JSON paths are relative.
def offenses(run, side)
  json(run, side)['files'].flat_map { |f| f['offenses'].map { |o| [o['cop_name'], [f['path'], o]] } }
end

# The emacs lines, without the directory of each side's copy.
def emacs(run, side)
  File.read("#{WORK}/#{run}.#{side}.emacs").scrub.gsub("#{WORK}/#{side}/", '').lines.map do |line|
    [line[%r{: [CWEFRI]: (?:\[\w+\] )?([\w/]+): }, 1], line]
  end
end

# Each cop error with its place, from stderr: the JSON report lists those of one cop and file once.
def raised(run, side)
  errors = File.read("#{WORK}/#{run}.#{side}.err").scrub.gsub("#{WORK}/#{side}/", '').lines(chomp: true)
  errors.grep(/\AAn error occurred while /).sort
end

# How many entries only one side has, by cop.
def differences(theirs, ours)
  left = theirs.tally
  right = ours.tally
  (left.keys | right.keys).each_with_object(Hash.new(0)) do |k, out|
    out[k.first] += (left.fetch(k, 0) - right.fetch(k, 0)).abs
  end
end

files = SIDES.flat_map { |s| json('lint', s)['files'].reject { |f| f['offenses'].empty? }.map { |f| f['path'] } }.uniq.sort
if mode == 'files'
  puts files
  exit
end

cops = cops.split(',')
# The cops the binary ran; nil: all of them, for it started no RuboCop.
ours = if File.exist?("#{WORK}/child.args")
         arguments = File.readlines("#{WORK}/child.args", chomp: true)
         taken = File.exist?("#{WORK}/child.taken") ? File.readlines("#{WORK}/child.taken", chomp: true) : []
         arguments[(arguments.index('--except') || -2) + 1].to_s.split(',') - taken
       end
runs = files.empty? ? %w[lint] : %w[lint correct-a correct-A]

checks = { 'json' => differences(offenses('lint', 'rubocop'), offenses('lint', 'rbcop')),
           'emacs' => differences(emacs('lint', 'rubocop'), emacs('lint', 'rbcop')) }
runs.drop(1).each do |run|
  checks[run.delete_prefix('correct')] = differences(offenses(run, 'rubocop'), offenses(run, 'rbcop'))
end
counts = offenses('lint', 'rubocop').map(&:first).tally

total = 0
idle = []
width = cops.map(&:size).max
cops.each do |cop|
  found = checks.sum { |_, by_cop| by_cop[cop] }
  total += found
  idle << cop if counts.fetch(cop, 0).zero?
  puts format("%-#{width}s  run by %-7s  offenses %5d  differences %5d (%s)%s",
              cop, ours.nil? || ours.include?(cop) ? 'binary' : 'RuboCop', counts.fetch(cop, 0), found,
              checks.map { |name, by_cop| "#{name} #{by_cop[cop]}" }.join(', '), idle.last == cop ? '  not exercised' : '')
end

# What the per-cop lines do not show: offenses of no named cop (Lint/Syntax), cop errors, the files
# inspected and their order, the summary, exit statuses and the corrected files.
other = checks.sum { |_, by_cop| by_cop.sum { |cop, n| cops.include?(cop) ? 0 : n } }
puts "offenses of other cops: #{other} differences" if other.positive?
total += other
same = total.zero?
runs.each do |run|
  statuses = SIDES.map { |s| status(run, s) }
  if statuses.uniq.size > 1
    puts "#{run}: exit status #{statuses.first} from RuboCop, #{statuses.last} from the binary"
    total += 1
  end
  theirs, mine = SIDES.map { |s| raised(run, s) }
  if theirs != mine
    puts "#{run}: cop errors differ (< RuboCop, > the binary)", (theirs - mine).map { |e| "  < #{e}" }, (mine - theirs).map { |e| "  > #{e}" }
    total += [(theirs - mine).size + (mine - theirs).size, 1].max
    same = false
  end
  next if !same || SIDES.map { |s| [json(run, s).except('metadata'), emacs(run, s)] }.uniq.size == 1

  puts "#{run}: the same offenses, but the files inspected, the order or the summary differ"
  total += 1
end
runs.drop(1).each do |run|
  changed = File.readlines("#{WORK}/#{run}.files", chomp: true)
  puts "#{run.delete_prefix('correct')}: #{files.size} files with offenses, #{changed.size} written differently"
  changed.each { |f| puts "  #{f} (#{run}.diff)" }
  total += changed.size
end

errors = raised('lint', 'rubocop')
puts "cop errors (the Ruby cop raises): #{errors.uniq.size}, the same on both sides" if errors.any? && errors == raised('lint', 'rbcop')
puts "not exercised (no offense in the project, so nothing is proved): #{idle.join(', ')}" unless idle.empty?
puts "differences: #{total}"
exit(total.zero? ? 0 : 1)
