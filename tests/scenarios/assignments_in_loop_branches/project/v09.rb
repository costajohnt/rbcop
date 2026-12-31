def m(a, b)
  x = 0
  while b
    puts x
    if a
      x += 1
    else
      c, x = foo
    end
  end
end
