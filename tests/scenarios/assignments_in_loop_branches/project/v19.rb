def m(a, b)
  x = 0
  b.each do
    if a
      c, x = foo
    else
      d, x = bar
    end
  end
end
