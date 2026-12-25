# frozen_string_literal: true

def optional(foo = begin Integer('q') rescue nil end)
  foo
end
