# frozen_string_literal: true

def comment?(line)
  if !((/^#/ =~ line))
    puts 'code'
  else
    puts 'comment'
  end
end

def blank?(line)
  return false unless /^\s*$/ =~ (line)

  true
end

def named?(line)
  puts !(/^(?:\w+)/ =~ line)
  x = (!((/a/ =~ line)))
  [1].each { |i| puts i unless /b/ =~ line }
  x
end

def chain(line)
  puts(/a/.match(line).pre_match.strip)
end
