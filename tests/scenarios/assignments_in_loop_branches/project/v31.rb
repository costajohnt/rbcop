def m(a, b)
  x = 0
  loop do
    if a
      for x in b do end
    else
      x += 1
    end
    retry if b
  end
  x
end
