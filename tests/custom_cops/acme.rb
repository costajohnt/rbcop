# frozen_string_literal: true

# examples/custom_cops.rs in Ruby, for the RuboCop that scripts/custom-cops.sh records: the same
# cops with the same default.yml. rbcop never reads it.
require 'lint_roller'

module Acme
  class Plugin < LintRoller::Plugin
    def about = LintRoller::About.new(name: 'rubocop-acme', version: '1.2.3')
    def supported?(context) = context.engine == :rubocop

    def rules(_context)
      LintRoller::Rules.new(type: :path, config_format: :rubocop, value: File.join(__dir__, 'default.yml'))
    end
  end
end

module RuboCop
  module Cop
    module Acme
      class NoSleep < Base
        extend AutoCorrector

        RESTRICT_ON_SEND = %i[sleep].freeze

        def on_send(node)
          return if node.receiver

          replacement = cop_config['Replacement']
          add_offense(node.loc.selector, message: "Use `#{replacement}`, not `sleep`.") do |corrector|
            corrector.replace(node.loc.selector, replacement)
          end
        end
      end

      class CommentLength < Base
        def on_new_investigation
          processed_source.comments.chunk_while { |a, b| a.loc.line + 1 == b.loc.line }.each do |block|
            next if block.size <= cop_config['Max']

            add_offense(block.first.source_range.join(block.last.source_range),
                        message: "Comment has #{block.size} lines (max #{cop_config['Max']}).")
          end
        end
      end

      class NotPorted < Base
      end
    end

    # Calls of one method.
    module Banned
      def on_send(node)
        add_offense(node.loc.selector, message: "Do not use `#{node.method_name}`.")
      end
      alias on_csend on_send
    end

    module Lint
      class NoPp < Base
        include Banned

        RESTRICT_ON_SEND = %i[pp].freeze
      end
    end

    module Style
      class NoTap < Base
        include Banned

        RESTRICT_ON_SEND = %i[tap].freeze
      end
    end

    module Rails
      class NoTouch < Base
        include Banned

        RESTRICT_ON_SEND = %i[touch].freeze
      end
    end
  end
end
