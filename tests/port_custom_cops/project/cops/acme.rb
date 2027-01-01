# frozen_string_literal: true

module RuboCop
  module Cop
    module Acme
      # `sleep` in a test.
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

      # Comment blocks longer than `Max`.
      class CommentLength < Base
        def on_new_investigation
          max = cop_config['Max']
          processed_source.comments.slice_when { |a, b| a.loc.line + 1 != b.loc.line }.each do |block|
            next if block.size <= max

            range = block.first.source_range.join(block.last.source_range)
            add_offense(range, message: "Comment has #{block.size} lines (max #{max}).")
          end
        end
      end
    end
  end
end
