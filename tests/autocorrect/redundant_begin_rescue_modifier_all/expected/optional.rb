# frozen_string_literal: true

def optional(foo = begin
  Integer('q')
rescue StandardError
  nil
end)
  foo
end
