def one
  foo rescue nil
end

def two
  bar
  foo rescue nil
end

def three
  begin
    foo rescue (1)
  end
end

define_method(:four) do
  foo rescue nil
end

@a ||= begin
  foo rescue nil
end

@b ||= begin
  bar
  foo rescue nil
end

@c ||= (
  foo
  bar
)

x.map { |a|
  begin
a.b rescue c
end
}.foo

x.map { |a|
  a
  a.b rescue c
}.foo

x.map { |a|
  a.b
}.foo
