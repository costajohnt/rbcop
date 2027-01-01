# frozen_string_literal: true

def other?(line, prefix)
  return false if not /^#{prefix}/ =~ line

  true
end
