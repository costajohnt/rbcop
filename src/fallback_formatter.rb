# Loaded by `rubocop --require` when rbcop runs RuboCop for the cops it does not implement
# (src/cli/fallback.rs). One line per offense (and `rbcop-fallback-uncached<TAB>path` after a file a cop
# raised an error or a warning on), whether a cop raised an error,
# `rbcop-fallback-custom<TAB>cop<TAB>autocorrect` for each cop rbcop implements whose class the
# required code replaced or patched (#809), then `rbcop-fallback-done`. Offenses are tab-separated:
#   path  begin_byte  end_byte  severity  correctable  corrected  global  cop  message  disabled  justification
#   corrections  source
# (justification empty when there is none; disabled offenses come only under --display-suppressed)
# with `\`, tab and newline escaped in path and message. Under -a/-A each correction round inspects
# a source of its own, and an offense's offsets are into the one it was found in (#1007): `source`
# is the number, from 0, of the `rbcop-fallback-source<TAB>hex(source)` line, written before the
# offense, that has it (empty without -a/-A: the file as it is). rbcop annotates messages itself
# (cop name, details, style guide URL), so RuboCop's annotation is turned off here.

require 'set'
require 'stringio'

RuboCop::Cop::MessageAnnotator.prepend(Module.new { def annotate(message) = message })

# rbcop loads the same configuration and has printed its warnings, the pending-cops banner and the
# missing-department warnings for its own cops in directives already, so the child keeps them to
# itself. A config error still reaches stderr: it is raised, and printed after the config is
# loaded. What the Ruby code the config requires prints while it loads (Ruby's warning about a
# constant it redefines) reaches stderr, as from RuboCop: rbcop runs no Ruby (#804).
module RbcopQuiet
  ERR = $stderr

  def self.loud
    quiet = $stderr
    $stderr = ERR
    yield
  ensure
    $stderr = quiet
  end

  def self.call
    err = $stderr
    $stderr = StringIO.new
    yield
  ensure
    $stderr = err
  end
end

RuboCop::ConfigStore.prepend(Module.new do
  %i[apply_options! options_config= force_default_config! for_dir].each do |m|
    define_method(m) { |*args| RbcopQuiet.call { super(*args) } }
  end
end)
RuboCop::FeatureLoader.prepend(Module.new { def load = RbcopQuiet.loud { super } })
# With --stdin and -a/-A the corrected source goes to the file rbcop names (RBCOP_FALLBACK_STDIN),
# which then corrects it further and prints it, rather than to stdout.
RuboCop::CLI::Command::ExecuteRunner.prepend(Module.new do
  private def maybe_print_corrected_source
    path = ENV.fetch('RBCOP_FALLBACK_STDIN', nil) or return super

    File.binwrite(path, @options[:stdin]) if @options[:stdin] && @options[:autocorrect]
  end
end)
# --except names cops a program linked into rbcop (RBCOP_REGISTERED), which only rbcop may have.
RuboCop::OptionsValidator.singleton_class.prepend(Module.new do
  def validate_cop_list(names) = super(names && (names - ENV.fetch('RBCOP_REGISTERED', '').split(',')))
end)
RuboCop::PendingCopsReporter.singleton_class.prepend(Module.new { def warn_if_needed(_config) = nil })
# rbcop warns about bare directive names of the cops in its registry (RBCOP_REGISTRY: the ones it
# implements, a plugin's lib/ classes, a `require:`d file's cop classes).
RbcopQuiet::IMPLEMENTED = (ENV.fetch('RBCOP_REGISTRY', '').split(',') + ['Lint/Syntax'])
                          .to_set { |name| name.split('/').last }
RuboCop::Cop::Registry.prepend(Module.new do
  private def print_department_missing_warning(name, path)
    super unless RbcopQuiet::IMPLEMENTED.include?(name.strip)
  end
end)

class RbcopFallbackFormatter < RuboCop::Formatter::BaseFormatter
  def file_finished(file, offenses)
    sources = {}.compare_by_identity
    offenses.each do |o|
      # rbcop reports syntax errors itself (and Lint/Syntax cannot be excluded), except in the
      # files it leaves wholly to RuboCop.
      next if o.cop_name == 'Lint/Syntax' && !ENV['RBCOP_FALLBACK_SYNTAX']

      loc = o.location
      if loc.is_a?(Parser::Source::Range)
        source = loc.source_buffer.source
        b = source[0, loc.begin_pos].bytesize
        e = source[0, loc.end_pos].bytesize
        global = 0
        number = (sources[loc.source_buffer] ||= write_source(source)) if options[:autocorrect]
      else
        b = e = 0
        global = 1
      end
      output.puts [esc(file), b, e, o.severity.name, o.correctable? ? 1 : 0, o.corrected? ? 1 : 0, global,
                   o.cop_name, esc(o.message), o.disabled? ? 1 : 0, esc(o.justification.to_s),
                   corrections(o), number].join("\t")
    end
    output.puts "rbcop-fallback-uncached\t#{esc(file)}" if RbcopFiles::UNCACHED.include?(file)
    # A cop that forks (rubocop-require_tools) would flush a copy of anything still buffered.
    output.flush
  end

  # With rbcop's result cache (#805, RBCOP_FALLBACK_HANDSHAKE: a directory), before any file is
  # inspected, where ResultCache.source_checksum would read them: the Ruby files loaded (but
  # this one, in a fresh directory each run) go to `loaded` there, `path<TAB>checksum` of each file
  # rbcop may cache to `checksums` (#1001), a line to stderr says so, and rbcop answers on fd 3
  # with the files it has offenses for, which are then skipped.
  def started(target_files)
    RbcopFiles.take_foreign_cops(options)
    dir = ENV.fetch('RBCOP_FALLBACK_HANDSHAKE', nil) or return

    # Before `loaded`: a directory's configuration may require more Ruby files.
    checksums = RbcopFiles.runner.send(:rbcop_checksums, target_files)
    File.write(File.join(dir, 'checksums'), checksums.map { |file, sum| "#{esc(file)}\t#{sum}\n" }.join)
    here = [File.dirname(File.expand_path(__FILE__)), File.dirname(File.realpath(__FILE__))]
    File.write(File.join(dir, 'loaded'), $LOADED_FEATURES.reject { |f| f.start_with?(*here) }.join("\n"))
    STDERR.write("\x1Erbcop-fallback-loaded\n")
    STDERR.flush
    # A wrapper that closed fd 3 leaves nothing skipped (rbcop then takes the child's offenses).
    IO.new(3, 'r').each_line { |line| RbcopFiles::CACHED << File.expand_path(line.chomp) }
  rescue SystemCallError, ArgumentError
    nil
  end

  # rbcop checks for the last line: RuboCop ran to the end. Runner calls this from an ensure, also
  # when an exception ends the run ($!). One that RuboCop does not rescue (NotImplementedError)
  # exits 1, as offenses do, and the files not inspected would count as clean.
  def finished(_inspected_files)
    return if $!

    # Runner#errors is not empty: RuboCop's run fails (ExecuteRunner#runner_status).
    output.puts 'rbcop-fallback-errors' if RbcopFiles::ERRORED.any?
    RbcopFiles::FOREIGN.each { |c| output.puts "rbcop-fallback-custom\t#{c.cop_name}\t#{c.support_autocorrect? ? 1 : 0}" }
    output.puts 'rbcop-fallback-done'
  end

  private

  # Returns the number of the line it writes.
  def write_source(source)
    output.puts "rbcop-fallback-source\t#{source.unpack1('H*')}"
    @sources = (@sources || -1) + 1
  end

  # Offense#corrections as `begin_byte,end_byte,hex(replacement)` joined by `;` (empty when none).
  def corrections(offense)
    return '' unless offense.respond_to?(:corrections) && offense.location.is_a?(Parser::Source::Range)

    source = offense.location.source_buffer.source
    offense.corrections.map do |c|
      [source[0, c.begin_pos].bytesize, source[0, c.end_pos].bytesize, c.replacement.unpack1('H*')].join(',')
    end.join(';')
  end

  ESCAPES = { '\\' => '\\\\', "\t" => '\\t', "\n" => '\\n' }.freeze

  def esc(s) = s.gsub(/[\\\t\n]/, ESCAPES)
end

# Which files the child inspects (#805). Most of its time goes to parsing, and a file no cop it
# runs may inspect has no offenses: such a file (Team#roundup_relevant_cops: enabled, not
# excluded_file?) is not parsed unless a directive in it may opt one of its cops in, nor is a
# file rbcop has cached offenses for (CACHED). The others are inspected, and rbcop keeps their
# offenses in its result cache, except for a file on which a cop raised an error or a warning,
# as Runner#save_in_cache: Runner#file_problems reports those before file_finished, also when the
# files are inspected in parallel worker processes.
module RbcopFiles
  CACHED = Set.new
  UNCACHED = Set.new
  ERRORED = Set.new
  # Any mode (CommentConfig#opted_in_by: enable, push, next, ...).
  DIRECTIVE = /(?:rubocop|standard)\s*:\s*[\w-]+.*/
  FOREIGN = []

  class << self
    attr_accessor :runner
  end

  # Whether a cop class declares an external dependency (Base's own checksum is nil).
  def self.dependent?(cop) = cop.instance_method(:external_dependency_checksum).owner != RuboCop::Cop::Base

  # A cop rbcop implements (excluded here) whose registered class is not RuboCop's or a native
  # plugin's own, as the Ruby code the config requires can make it: a class of its own with the
  # same badge (`Class.new`, #809) or a module prepended or included into the cop's class
  # (rubocop-inflector, #819). Such a class, or a method of it or of its ancestors below
  # Base, comes from a file outside those gems and Ruby's own library. RuboCop runs that class,
  # so the child does (it is taken off --except) and rbcop does not. Lazily registered cops not
  # loaded yet are RuboCop's own. What the user excludes (RBCOP_FALLBACK_EXCEPT) stays excluded.
  def self.take_foreign_cops(options)
    except = Array(options[:except])
    return if except.empty?

    excluded = ENV.fetch('RBCOP_FALLBACK_EXCEPT', '').split(',')
    # A server asks for every request: the answer changes only with the Ruby files loaded.
    seen = [$LOADED_FEATURES.size, except, excluded]
    if @seen == seen
      options[:except] = except - FOREIGN.map(&:cop_name)
      return
    end
    @seen = seen
    FOREIGN.clear

    native = (except - excluded).to_set
    gems = %w[rubocop rubocop-ast] + ENV.fetch('RBCOP_NATIVE_GEMS', '').split(',')
    roots = gems.filter_map { |g| Gem.loaded_specs[g]&.full_gem_path }
    roots << File.expand_path('../../../..', Object.const_source_location('RuboCop::Cop::Base').first)
    roots << RbConfig::CONFIG['rubylibdir']
    real = Hash.new do |h, f|
      h[f] = begin
        File.realpath(f)
      rescue SystemCallError
        f
      end
    end
    roots = roots.map { |r| "#{real[r]}/" }
    foreign = ->(location) { (file = location&.first) && !roots.any? { |r| real[file].start_with?(r) } }
    registry = RuboCop::Cop::Registry.global
    registry.send(:clear_enrollment_queue)
    registry.instance_variable_get(:@cops_by_badge).each_value do |cop|
      next unless cop.is_a?(Class) && cop.name && native.include?(cop.cop_name)

      own = cop.ancestors.take_while { |m| m != RuboCop::Cop::Base }
      methods = own.flat_map { |m| (m.instance_methods(false) + m.private_instance_methods(false)).map { [m, _1] } }
      FOREIGN << cop if foreign.(Object.const_source_location(cop.name)) ||
                        methods.any? { |m, name| foreign.(m.instance_method(name).source_location) }
    end
    options[:except] = except - FOREIGN.map(&:cop_name)
  end
end

RuboCop::Runner.prepend(Module.new do
  private def inspect_files(files)
    RbcopFiles.runner = self
    super
  end

  # The files rbcop may cache, each with what ResultCache#context_checksum would hash for it: the
  # checksum of its config's standby team (empty when no cop of the team declares a dependency).
  # In file order, as each config's registry holds the cops loaded by then. Left out: a file of a
  # config whose checksum raises (process_file then raises it, as RuboCop does), and one with a
  # directive that may opt in a dependent cop its config disables. Such a cop is not in the
  # team, so RuboCop's own cache misses a change of its dependency.
  private def rbcop_checksums(files)
    by_config = {}.compare_by_identity
    files.filter_map do |file|
      config = @config_store.for_file(file)
      checksum, disabled = by_config[config] ||= rbcop_checksum(config)
      next unless checksum
      next [file, checksum] if disabled.empty?

      registry = mobilized_cop_classes(config)
      opted_in = rbcop_named(rbcop_directives(file), disabled).filter_map { |name| registry.find_by_cop_name(name) }
      [file, checksum] if opted_in.none? { |cop| RbcopFiles.dependent?(cop) }
    rescue StandardError, ScriptError
      nil
    end
  end

  # The checksum for `config`'s files (nil when it raises), and the names of the cops it disables
  # that are dependent or not loaded yet. The team is built early only for a dependent cop.
  private def rbcop_checksum(config)
    registry = mobilized_cop_classes(config)
    enabled = registry.enabled(config)
    dependent = enabled.any? { |cop| RbcopFiles.dependent?(cop) }
    disabled = registry.instance_variable_get(:@cops_by_badge).reject do |_badge, cop|
      cop.is_a?(Class) && (enabled.include?(cop) || !RbcopFiles.dependent?(cop))
    end
    [dependent ? standby_team(config).external_dependency_checksum : '', disabled.keys.map(&:to_s)]
  rescue StandardError, ScriptError
    [nil, []]
  end

  private def process_file(file)
    # Runner#file_offense_cache: with RuboCop's cache on (rbcop's here) the standby team is built
    # for every file's config, inspected or not, and asked for its checksum.
    standby_team(@config_store.for_file(file)).external_dependency_checksum if ENV['RBCOP_FALLBACK_HANDSHAKE']
    return [] if RbcopFiles::CACHED.include?(File.expand_path(file))
    return [] unless ENV['RBCOP_FALLBACK_SYNTAX'] || rbcop_inspects?(file)

    super
  end

  private def file_problems(file, errors, warnings)
    RbcopFiles::UNCACHED << file
    RbcopFiles::ERRORED << file unless errors.empty?
    super
  end

  private def rbcop_inspects?(file)
    config = @config_store.for_file(file)
    # Runner#mobilize_team's own memo: the team RuboCop builds to inspect files of this config,
    # built now rather than when the first of them is parsed (no constructor runs more often).
    @inspection_team_by_config ||= {}.compare_by_identity
    team = @inspection_team_by_config[config] ||= assemble_team(config)
    # Asked within RuboCop's per-file cycle (Team#investigate_with_corrector): be_ready gives the
    # file fresh cop instances (the investigation then uses them), and a file not inspected
    # leaves the team not ready, as that method's ensure does, so the next file gets fresh ones.
    team.send(:be_ready)
    registry = mobilized_cop_classes(config)
    relevant = team.cops.any? do |cop|
      cop.cop_name != 'Lint/Syntax' && registry.enabled?(cop, config) && !cop.excluded_file?(file)
    rescue StandardError
      true
    end
    return true if relevant || rbcop_opted_in?(file)

    team.instance_variable_set(:@ready, false)
    false
  end

  # A directive in the file may opt one of the child's cops in (any mode, naming the cop or its
  # department).
  private def rbcop_opted_in?(file)
    lines = rbcop_directives(file)
    return false if lines.empty?

    @rbcop_names ||= RuboCop::Cop::Registry.global.names - Array(@options[:except]) - ['Lint/Syntax']
    rbcop_named(lines, @rbcop_names).any?
  rescue SystemCallError
    true
  end

  private def rbcop_directives(file)
    (@options[:stdin]&.b || File.binread(file)).scan(RbcopFiles::DIRECTIVE)
  end

  # Those of `names` the directives may name, themselves or by their department.
  private def rbcop_named(lines, names)
    names.select do |name|
      department, _, cop = name.rpartition('/')
      lines.any? { |l| l.include?(cop) || (!department.empty? && l.include?(department)) }
    end
  end
end)
