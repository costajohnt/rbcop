def m(a, b)
  x = 0
  loop do
    if a
      x = 1
    else
      x += 1
    end
    retry if b
  end
  x
end
