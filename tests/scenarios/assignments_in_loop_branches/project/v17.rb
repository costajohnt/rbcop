def m(a, b)
  x = 0
  b.each do
    if a
      x += 1
    else
      c, x = foo
    end
  end
end
