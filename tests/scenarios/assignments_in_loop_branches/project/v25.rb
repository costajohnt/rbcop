def m(a, b)
  x = 0
  loop do
    if a
      x += 1
    else
      c, x = foo
    end
    retry if b
  end
  x
end
