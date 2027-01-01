# Appended to fallback_formatter.rb for `--lsp` and `--mcp` (src/cli/fallback.rs, Server): this
# RuboCop loads the project's configuration and cops once, then inspects one buffer per request
# until rbcop closes its stdin. A request is a line of JSON on stdin; a reply is MARK and a line of
# JSON on stdout, whose `report` is what RbcopFallbackFormatter writes.

require 'json'

module RbcopServer
  MARK = "\x1Erbcop-fallback "
  # Taken before any of the project's Ruby runs, which then finds an empty stdin and prints to
  # stderr: it can neither eat a request nor write into a reply (or rbcop's own protocol).
  REQUESTS = $stdin.dup.binmode
  REPLIES = $stdout.dup.binmode
  $stdin.reopen(File::NULL)
  $stdout.reopen($stderr)
  # rbcop removes the preloaded file once this process serves: a Ruby that a cop starts must not
  # ask for it.
  ENV['RUBYOPT'] = ENV['RUBYOPT'].to_s.split.reject { |o| o == ENV['RBCOP_FALLBACK_PRELOAD'] }.join(' ')

  # LSP::StdinRunner with a formatter. A subclass, as that is: the ruby_extractors a plugin
  # (rubocop-erb) adds to Runner do not apply, whose corrections have the wrong offsets in a buffer.
  # The project index is built once, until rbcop says that files changed on disk.
  class Buffer < RuboCop::Runner
    INDEX = {}

    def report = @report ||= StringIO.new

    private

    def formatter_set
      @formatter_set ||= RuboCop::Formatter::FormatterSet.new(@options).tap do |set|
        set << RbcopFallbackFormatter.new(report, @options)
      end
    end

    def build_project_index(files)
      super unless INDEX.key?(:built)
      @project_index = INDEX[:built] ||= @project_index
    end
  end

  # Every file Ruby loads (require, require_relative, load, autoload) passes here: one that a client
  # had rbcop write must not run, as a tool call would then execute what it wrote.
  WRITTEN = []
  module LoadGuard
    def load_iseq(path)
      if WRITTEN.any? { |file| File.identical?(file, path) }
        raise "#{path} was written through this server, which does not run it; restart the server to load it"
      end

      super if defined?(super)
    end
  end
  LOADERS = RubyVM::InstructionSequence.singleton_class
  LOADERS.prepend(LoadGuard)
  # bootsnap, which a project's cop may load, prepends a load_iseq that need not call this one: the
  # guard goes back in front.
  LOADERS.singleton_class.prepend(Module.new { def prepend(*) = super.tap { super(LoadGuard.dup) } })

  def self.reply(hash)
    REPLIES.write(MARK, JSON.generate(hash), "\n")
    REPLIES.flush
  end

  def self.serve(config_store)
    requests = Queue.new
    # Read in a thread, so that a cop that never returns does not outlive rbcop.
    Thread.new do
      while (line = REQUESTS.gets)
        requests << line
      end
    ensure
      exit!(0)
    end
    reply({})
    loop { reply(inspect_buffer(JSON.parse(requests.pop, symbolize_names: true), config_store)) }
  end

  def self.inspect_buffer(request, config_store)
    request[:lsp] ? RuboCop::LSP.enable : RuboCop::LSP.disable
    ENV['RBCOP_FALLBACK_SYNTAX'] = request[:every_cop] ? '1' : nil
    ENV['RBCOP_FALLBACK_EXCEPT'] = request[:excluded].join(',')
    WRITTEN.replace(request[:written])
    Buffer::INDEX.clear if request[:reset_index]
    [RbcopFiles::UNCACHED, RbcopFiles::ERRORED].each(&:clear)
    options = { force_exclusion: true, editing: request[:editing], except: request[:except], stdin: request[:source] }
    options[:only] = request[:only] unless request[:only].empty?
    options.merge!(autocorrect: true, safe_autocorrect: request[:autocorrect] == 'safe') if request[:autocorrect]
    # The configuration of the file's directory may require more Ruby code.
    config_store.for_file(request[:path])
    runner = Buffer.new(options, config_store)
    runner.run([request[:path]])
    { report: runner.report.string.scrub, source: options[:stdin], errors: runner.errors.map(&:to_s),
      warnings: runner.warnings.map(&:to_s),
      looped: runner.errors.any?(RuboCop::Runner::InfiniteCorrectionLoop) }
  rescue StandardError, ScriptError, SystemStackError => e
    { failed: "#{e.class}: #{e.message}".scrub }
  end
end

RuboCop::CLI::Command::ExecuteRunner.prepend(Module.new { def run = RbcopServer.serve(@config_store) })
