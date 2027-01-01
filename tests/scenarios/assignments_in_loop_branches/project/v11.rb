def m(a, b)
  x = 0
  while b
    puts x
    if a
      c, x = foo
    else
      d, x = bar
    end
  end
end
