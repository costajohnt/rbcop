# frozen_string_literal: true

# Loaded into RuboCop by scaffold.sh (`rubocop --require scaffold.rb --show-cops ...`): records which
# config entry loads which cop class while RuboCop reads the project's config, and writes the crate
# when it is done. RuboCop's own registry names the cops, so nothing is guessed from Ruby text.
#
# Environment (scaffold.sh sets it): PORT_OUT, PORT_RBCOP (this checkout), PORT_DEP (the `rbcop`
# dependency's value in Cargo.toml) and PORT_MIMALLOC.

require 'fileutils'
require 'pathname'

# Whatever the locale (LC_ALL=C reads files as US-ASCII).
Encoding.default_external = Encoding::UTF_8

module PortCustomCops
  Entry = Struct.new(:dir, :feature, :cops)
  LoadedCop = Struct.new(:name, :file, :line, :autocorrect, :options)

  # What every cop's config may have: these stay in the project's config, where they are.
  COMMON = %w[
    Enabled Include Exclude Severity Description Details StyleGuide Reference References Safe SafeAutoCorrect
    AutoCorrect VersionAdded VersionChanged inherit_mode
  ].freeze

  class << self
    def entries = @entries ||= []
    def configs = @configs ||= []

    def registered = RuboCop::Cop::Registry.global.to_a

    def record(dir, feature)
      before = registered
      result = yield
      entries << Entry.new(dir, feature, registered - before)
      result
    end

    def write
      Crate.new(entries, configs).write
    end
  end

  # FeatureLoader.load: one `require:` entry (or a plugin's require).
  module Features
    def load(config_directory_path:, feature:)
      PortCustomCops.record(config_directory_path, feature) { super }
    end
  end

  # Every config file RuboCop reads.
  module Configs
    def load_yaml_configuration(path)
      PortCustomCops.configs << File.expand_path(path)
      super
    end
  end

  # The crate and its config overlay.
  class Crate
    def initialize(entries, configs)
      @project = Dir.pwd
      @out = ENV.fetch('PORT_OUT')
      @configs = configs.uniq.select { |c| inside?(c) }
      @config = RuboCop::ConfigStore.new.for_pwd
      # A local file: `./x`, `../x` or an absolute path. Gems are not this script's business.
      @entries = entries.select { |e| e.feature.start_with?('.', '/') && !e.cops.empty? }
      @base = File.basename(@project).downcase.gsub(/[^a-z0-9]+/, '-').gsub(/\A-+|-+\z/, '')
      @plugin = "rubocop-#{@base}"
      @plugin += '-cops' if native_source.include?(%(gem: "#{@plugin}"))
    end

    def write
      abort_with('no `require:` entry of the config loads a local Ruby file with a cop') if @entries.empty?
      # An entry moves to the plugin whole: one file may define several cops.
      @moved, @left = @entries.partition { |e| e.cops.none? { |c| taken?(c.badge.to_s) } }
      @cops = describe(@moved)
      @stuck = describe(@left)
      overlay = edited_configs
      write_file('Cargo.toml', cargo_toml)
      write_file('default.yml', default_yml)
      write_file('src/main.rs', main_rs)
      (@cops + @stuck).each { |c| write_file("src/#{mod(c.name)}.rs", stub(c)) }
      write_file('rubocop_plugin.rb', plugin_rb) unless @moved.empty?
      write_file('cops.txt', (@cops + @stuck).map { |c| "#{c.name}\n" }.join)
      overlay.each { |path, text| write_file("overlay/#{path}", text) }
      report(overlay)
    end

    private

    def abort_with(message)
      warn "scaffold: #{message}"
      $stdout.flush
      exit!(1)
    end

    def inside?(path) = path.start_with?("#{@project}/")

    def relative(path) = Pathname(path).relative_path_from(Pathname(@project)).to_s

    def native_source
      @native_source ||= File.read(File.join(ENV.fetch('PORT_RBCOP'), 'src/helpers/cop_registry.rs'))
    end

    # The departments `rbcop::register` refuses: RuboCop's own and those of the plugins rbcop has.
    def taken?(name)
      @taken ||= core_departments | native_source.scan(/departments: &\[(.*)\]/).join(',').scan(/"([^"]+)"/).flatten
      @taken.include?(name.rpartition('/').first)
    end

    def core_departments
      yaml = File.read(File.join(ENV.fetch('PORT_RBCOP'), 'config/default.yml'))
      yaml.scan(%r{^([A-Z]\w+)/\w+:}).flatten.uniq
    end

    def describe(entries)
      entries.flat_map(&:cops).map do |cop|
        file, line = Object.const_source_location(cop.name)
        options = @config.for_cop(cop).reject { |k, _| COMMON.include?(k) }
        LoadedCop.new(cop.badge.to_s, file, line, cop.support_autocorrect?, options)
      end
    end

    def mod(name) = name.gsub('/', '_').gsub(/([a-z0-9])([A-Z])/, '\1_\2').gsub(/([A-Z]+)([A-Z][a-z])/, '\1_\2').downcase

    def struct(name) = name.split('/').last

    def source(cop) = inside?(cop.file) ? relative(cop.file) : cop.file

    def cargo_toml
      <<~TOML
        [package]
        name = "#{@base}-rbcop"
        version = "0.1.0"
        edition = "2024"
        publish = false

        # Not a member of a workspace the project may have.
        [workspace]

        [dependencies]
        # An exact version: any rbcop release before 1.0 may change the API (docs/custom-cops.md).
        rbcop = #{ENV.fetch('PORT_DEP')}

        # The allocator rbcop's own binary uses on Linux, on the version line rbcop uses.
        [target.'cfg(target_os = "linux")'.dependencies]
        mimalloc = { version = "#{ENV.fetch('PORT_MIMALLOC')}", default-features = false }

        [profile.release]
        lto = "thin"
      TOML
    end

    def default_yml
      entries = @cops.map do |c|
        body = { 'Enabled' => true }.merge(c.options)
        YAML.dump(c.name => body).delete_prefix("---\n")
      end
      <<~YML + (entries.empty? ? "{}\n" : entries.join("\n"))
        # The defaults of the cops in rubocop_plugin.rb, for rbcop and for RuboCop. `Include`, `Exclude`,
        # `Severity` and `Enabled: false` stay in the project's own config.
      YML
    end

    def main_rs
      ported = @cops.map { |c| "    // Registered { name: \"#{c.name}\", cop: &#{mod(c.name)}::#{struct(c.name)} },\n" }
      <<~RUST
        //! rbcop with the cops of #{@base}, ported from Ruby (docs/porting-custom-cops.md in rbcop).

        #{(@cops + @stuck).map { |c| "mod #{mod(c.name)};" }.sort.join("\n")}

        use rbcop::{Plugin, Registered};

        #[cfg(target_os = "linux")]
        #[global_allocator]
        static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

        /// The ported cops. RuboCop runs every other cop of default.yml: uncomment a line once its port
        /// matches RuboCop (scripts/port-custom-cops/parity.sh in rbcop).
        #[rustfmt::skip]
        const PORTED: &[Registered] = &[
        #{ported.join}];

        const PLUGIN: Plugin = Plugin {
            name: "#{@plugin}",
            version: env!("CARGO_PKG_VERSION"),
            default_yml: include_str!("../default.yml"),
            cops: PORTED,
        };

        fn main() -> std::process::ExitCode {
            if let Err(e) = rbcop::register(&[PLUGIN]) {
                eprintln!("{e}");
                return 2.into();
            }
            rbcop::cli::main()
        }
      RUST
    end

    def stub(cop)
      stuck = @stuck.include?(cop)
      status = if stuck
                 "Not portable yet: rbcop::register refuses cops in the #{cop.name.rpartition('/').first} department (or the Ruby\n" \
                   "//! file has another cop that is in such a department), so the config still requires the file."
               else
                 'A stub: RuboCop runs this cop until its line in main.rs is uncommented.'
               end
      <<~RUST
        //! #{cop.name}, from #{source(cop)}:#{cop.line}
        //! #{status}

        use rbcop::prelude::*;

        #[allow(dead_code)]
        pub struct #{struct(cop.name)};

        impl Cop for #{struct(cop.name)} {
            fn correctable(&self) -> bool {
                #{cop.autocorrect}
            }
        }
      RUST
    end

    # What RuboCop loads for the plugin: the project's Ruby files, unchanged.
    def plugin_rb
      root = inside?(@out) ? %(File.expand_path('#{Pathname(@project).relative_path_from(Pathname(@out))}', __dir__)) : @project.inspect.tr('"', "'")
      files = @moved.map do |e|
        path = File.expand_path(e.feature, e.dir)
        "  '#{relative(path)}' => %w[#{e.cops.map { |c| c.badge.to_s }.join(' ')}],\n"
      end
      <<~RUBY
        # frozen_string_literal: true

        # The Ruby side of #{@plugin}: RuboCop loads the project's own cops through it, whether it
        # runs alone or as rbcop's fallback for the cops not ported yet.
        require 'lint_roller'

        root = #{root}
        # Each file with its cops. rbcop's fallback names the ported ones in RBCOP_REGISTERED, and would
        # run the Ruby class of any it finds loaded, not the port: so a file goes once all of it is ported.
        ported = ENV.fetch('RBCOP_REGISTERED', '').split(',')
        {
        #{files.join}}.each { |file, cops| require File.join(root, file) unless (cops - ported).empty? }

        module RbcopPort
          # Named in the config as `plugin_class_name`.
          class Plugin < LintRoller::Plugin
            def about
              LintRoller::About.new(name: '#{@plugin}', version: '0.1.0')
            end

            def supported?(context)
              context.engine == :rubocop
            end

            def rules(_context)
              LintRoller::Rules.new(type: :path, config_format: :rubocop, value: File.join(__dir__, 'default.yml'))
            end
          end
        end
      RUBY
    end

    # The project's config files with the moved `require:` entries gone and the plugin named, by path.
    def edited_configs
      edited = {}
      @moved.each do |entry|
        files = @configs.select { |c| File.dirname(c) == File.expand_path(entry.dir) }
        path = files.find { |c| requires_line(edited[c] || File.read(c), entry.feature) }
        abort_with("cannot edit out `#{entry.feature}`: write each `require:` entry on a line of its own") unless path
        lines = (edited[path] || File.read(path)).lines
        lines.delete_at(requires_line(lines.join, entry.feature))
        edited[path] = without_empty_require(lines).join
      end
      return {} if edited.empty?

      main = @configs.first
      edited[main] = with_plugin(edited[main] || File.read(main))
      edited.transform_keys { |c| relative(c) }
    end

    def requires_line(text, feature)
      quoted = /['"]?#{Regexp.escape(feature)}['"]?\s*(?:#.*)?$/
      text.lines.index { |l| l.match?(/^\s*-\s+#{quoted}/) || l.match?(/^require:\s+#{quoted}/) }
    end

    def without_empty_require(lines)
      at = lines.index { |l| l.match?(/^require:\s*(#.*)?$/) } or return lines
      item = lines[(at + 1)..].find { |l| !l.match?(/^\s*(#.*)?$/) }
      lines.delete_at(at) unless item&.match?(/^\s*-/)
      lines
    end

    def with_plugin(text)
      path = inside?(@out) ? "./#{relative(@out)}/rubocop_plugin.rb" : "#{@out}/rubocop_plugin.rb"
      lines = text.lines
      at = lines.index { |l| l.start_with?('plugins:') }
      if at.nil?
        item = plugin_item('  ', path)
        lines.insert(lines.first&.start_with?('---') ? 1 : 0, "plugins:\n", item, "\n")
      elsif lines[at].match?(/^plugins:\s*(#.*)?$/)
        indent = lines[(at + 1)..].find { |l| l.match?(/^\s*-/) }.to_s[/^\s*/]
        lines.insert(at + 1, plugin_item(indent, path))
      else
        abort_with('cannot add to `plugins:`: write each of its entries on a line of its own')
      end
      lines.join
    end

    def plugin_item(indent, path)
      "#{indent}- #{@plugin}:\n#{indent}    require_path: #{path}\n#{indent}    plugin_class_name: RbcopPort::Plugin\n"
    end

    def write_file(name, text)
      path = File.join(@out, name)
      FileUtils.mkdir_p(File.dirname(path))
      File.write(path, text)
    end

    def report(overlay)
      out = ["#{@cops.size + @stuck.size} cops, crate in #{@out}"]
      out += @cops.map { |c| "  stub     #{c.name} (#{source(c)}:#{c.line})" }
      out += @stuck.map { |c| "  blocked  #{c.name} (#{source(c)}:#{c.line}): its department, or one in its file, is not a plugin's" }
      out << "config to use with the binary: #{overlay.keys.map { |k| "overlay/#{k}" }.join(', ')}" unless overlay.empty?
      nested = Dir.glob('**/.rubocop.yml', File::FNM_DOTMATCH, base: @project).select do |c|
        path = File.join(@project, c)
        !@configs.include?(path) && !path.start_with?("#{@out}/") && File.read(path).match?(/^require:/)
      end
      out << "not read (a directory's own config with `require:`): #{nested.join(', ')}" unless nested.empty?
      warn out
    end
  end
end

RuboCop::FeatureLoader.singleton_class.prepend(PortCustomCops::Features)
RuboCop::ConfigLoader.singleton_class.prepend(PortCustomCops::Configs)
at_exit do
  # A config RuboCop cannot load: it has said so.
  PortCustomCops.write if $!.nil? || ($!.is_a?(SystemExit) && $!.success?)
rescue StandardError => e
  warn "scaffold: #{e.full_message}"
  exit!(1)
end
