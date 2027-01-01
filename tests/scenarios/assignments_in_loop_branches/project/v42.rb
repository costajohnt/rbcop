def m(a, b)
  x = 0
  while b
    if a
      c, x = foo
    else
      x ||= 1
    end
  end
end
