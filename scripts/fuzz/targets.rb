# Do rbcop and RuboCop accept the same files under an older target Ruby? Below 3.3 RuboCop parses with
# the parser gem, whose errors rbcop works out itself (src/legacy_syntax.rs, src/legacy_escapes.rs).
# usage: RUBOCOP=... RBENV_VERSION=4.0.6 rbenv exec ruby scripts/fuzz/targets.rb <variant-dir>... [--targets=2.7,3.2]
# env: RBCOP (default target/release/rbcop)
# Runs Lint/Syntax alone on the variants of scripts/fuzz/mutate.rb. Only which files are rejected counts:
# where and in which words is a documented difference (docs/known-gaps.md). Fails when one tool rejects a
# file the other accepts, and when there was nothing to compare.
require 'open3'
require 'shellwords'
require 'tmpdir'

RUBOCOP = Shellwords.split(ENV.fetch('RUBOCOP', 'rubocop'))
RBCOP = File.expand_path(ENV.fetch('RBCOP', File.join(__dir__, '../../target/release/rbcop')))
options, dirs = ARGV.partition { _1.start_with?('--') }
targets = (options.filter_map { _1[/\A--targets=(.*)/, 1] }.last || '2.7,3.2').split(',')
abort 'usage: targets.rb <variant-dir>... [--targets=2.7,3.2]' if dirs.empty?
files = dirs.flat_map { Dir.glob(File.join(File.expand_path(_1), '*.rb')) }.sort
abort 'targets: no variants' if files.empty?

def rejected(name, cmd, config)
  args = ['-c', config, '--only', 'Lint/Syntax', '--cache', 'false', '--format', 'files', *cmd.drop(1)]
  out, err, status = Open3.capture3({ 'RBCOP_FALLBACK' => '0' }, *cmd.first, *args)
  abort "targets: #{name} failed (#{status}): #{err.lines.last}" unless [0, 1].include?(status.exitstatus)
  out.lines.map(&:chomp).reject(&:empty?)
end

bad = Dir.mktmpdir do |tmp|
  targets.map do |target|
    Thread.new do
      config = File.join(tmp, "#{target}.yml")
      File.write(config, "AllCops:\n  TargetRubyVersion: #{target}\n  SuggestExtensions: false\n")
      rubocop, rbcop = { 'RuboCop' => RUBOCOP, 'rbcop' => [RBCOP] }.map do |name, cmd|
        Thread.new { rejected(name, [cmd, *files], config) }
      end.map(&:value)
      one = (rubocop - rbcop).map { "< #{_1}" } + (rbcop - rubocop).map { "> #{_1}" }
      nothing = rubocop.empty? || rubocop.size == files.size
      ["target #{target}: #{files.size} files, RuboCop rejects #{rubocop.size}, only one tool rejects #{one.size}",
       one, nothing]
    end
  end.map(&:value)
end
bad.each { |line, one,| puts line, one.first(20) }
exit bad.none? { |_, one, nothing| one.any? || nothing }
