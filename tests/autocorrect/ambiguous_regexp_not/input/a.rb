# frozen_string_literal: true

def comment?(line)
  if not /^#/ =~ line
    puts 'code'
  else
    puts 'comment'
  end
end

def blank?(line)
  return false if not /^\s*$/ =~ (line)

  true
end

def named?(line)
  puts not(/^(?<name>\w+)/ =~ line)
  x = (not /a/ =~ line)
  [1].each { |i| puts i if not /b/ =~ line }
  x
end

def chain(line)
  puts /a/.match(line).pre_match.strip
end
