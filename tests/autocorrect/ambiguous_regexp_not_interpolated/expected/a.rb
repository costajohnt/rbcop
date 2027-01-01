# frozen_string_literal: true

def other?(line, prefix)
  return false if !((/^#{prefix}/ =~ line))

  true
end
