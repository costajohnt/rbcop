def one
  return foo rescue nil
end

def two
  bar
  return foo rescue nil
end

def three
  begin
    return foo rescue (return 1)
  end
end

define_method(:four) do
  return foo rescue nil
end

@a ||= begin
  foo rescue nil
end

@b ||= begin
  bar
  foo rescue nil
end

@c ||= begin
  foo
  bar
end

x.map do |a|
  a.b rescue c
end.foo

x.map do |a|
  a
  a.b rescue c
end.foo

x.map do |a|
  a.b
end.foo
