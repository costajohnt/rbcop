# frozen_string_literal: true

def pick(bar)
  if bar
    puts 1
    return begin
      Integer('q') rescue nil
    end
  end
  :fell_through
end
