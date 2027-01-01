# frozen_string_literal: true

# The Ruby side of rubocop-acme: RuboCop loads the project's own cops through it, whether it
# runs alone or as rbcop's fallback for the cops not ported yet.
require 'lint_roller'

root = File.expand_path('../..', __dir__)
# Each file with its cops. rbcop's fallback names the ported ones in RBCOP_REGISTERED, and would
# run the Ruby class of any it finds loaded, not the port: so a file goes once all of it is ported.
ported = ENV.fetch('RBCOP_REGISTERED', '').split(',')
{
  'cops/acme' => %w[Acme/NoSleep Acme/CommentLength],
  'cops/not_ported.rb' => %w[Acme/NotPorted],
}.each { |file, cops| require File.join(root, file) unless (cops - ported).empty? }

module RbcopPort
  # Named in the config as `plugin_class_name`.
  class Plugin < LintRoller::Plugin
    def about
      LintRoller::About.new(name: 'rubocop-acme', version: '0.1.0')
    end

    def supported?(context)
      context.engine == :rubocop
    end

    def rules(_context)
      LintRoller::Rules.new(type: :path, config_format: :rubocop, value: File.join(__dir__, 'default.yml'))
    end
  end
end
