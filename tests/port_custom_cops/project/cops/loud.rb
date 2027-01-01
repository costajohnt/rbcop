# frozen_string_literal: true

module RuboCop
  module Cop
    module Style
      # In a department `rbcop::register` refuses.
      class Loud < Base
        def on_str(node)
          add_offense(node, message: 'Do not shout.') if node.value.end_with?('!')
        end
      end
    end
  end
end
