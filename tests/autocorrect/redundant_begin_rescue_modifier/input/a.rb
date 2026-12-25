def control
  begin
    foo
  end
end

def optional(a = begin foo rescue nil end)
  a
end

def keyword(a: begin foo rescue nil end)
  a
end

def leave(bar)
  if bar
    return begin
      foo rescue nil
    end
  end
  [1].each { |x| next begin foo rescue x end if x }
  loop { break begin foo rescue nil end if bar }
  yield begin foo rescue nil end
  1
end

a = [begin foo rescue nil end, 2]
b = { c: begin foo rescue nil end, d: 2 }
bar(e: begin foo rescue nil end)
bar(*begin foo rescue nil end)
f = begin foo rescue nil end
@g ||= begin
  foo rescue {}
end

begin
  foo rescue nil
end

if f
  begin
    foo rescue nil
  end
elsif b
  begin foo rescue nil end
else
  begin foo rescue nil end
end

case begin foo rescue nil end
when 1 then begin foo rescue nil end
else begin foo rescue nil end
end

case a
in [1] then begin foo rescue nil end
end

while f
  begin foo rescue nil end
end

f ? begin foo rescue nil end : 1

foo do
  begin
    foo rescue nil
  end
end
