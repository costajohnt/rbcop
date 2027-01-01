# frozen_string_literal: true

module RuboCop
  module Cop
    module Acme
      # A cop with no Rust: RuboCop runs it.
      class NotPorted < Base
        def on_gvar(node)
          add_offense(node, message: 'No global variables.')
        end
      end
    end
  end
end
