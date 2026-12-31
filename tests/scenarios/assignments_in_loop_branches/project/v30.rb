def m(a, b)
  x = 0
  loop do
    case a
    when 1
      c, (x, y) = foo
    when 2
      x += 1
    else
      x &&= 1
    end
    retry if b
  end
  x
end
