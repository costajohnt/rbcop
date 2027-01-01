# frozen_string_literal: true

def a
  @a ||= begin
    return 1 if x

    2
  end
end
