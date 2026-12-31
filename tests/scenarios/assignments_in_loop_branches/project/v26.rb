def m(a, b)
  x = 0
  loop do
    if a
      c, x = foo
    else
      x ||= 1
    end
    retry if b
  end
  x
end
