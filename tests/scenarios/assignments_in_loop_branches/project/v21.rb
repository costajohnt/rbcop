def m(a, b)
  x = 0
  b.each do
    if a
      x += 2
    else
      x += 1
    end
  end
end
