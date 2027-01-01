def m(a, b)
  x = 0
  if a
    c, x = foo
  else
    x ||= 1
  end
end
