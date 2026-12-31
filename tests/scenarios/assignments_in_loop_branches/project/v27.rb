def m(a, b)
  x = 0
  loop do
    if a
      c, x = foo
    else
      d, x = bar
    end
    retry if b
  end
  x
end
