def m(a, b)
  x = 0
  b.each do
    if a
      c, x = foo
    else
      x ||= 1
    end
  end
end
