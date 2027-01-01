# frozen_string_literal: true

def other?(_line, prefix)
  return false if !(/^#{prefix}/ =~ line)

  true
end
