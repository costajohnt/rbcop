def m(a, b)
  while b
    case a
    when 1
      c, (x, y) = foo
    when 2
      x += 1
    else
      x &&= 1
    end
    puts x
  end
end
