def a
  foo rescue (x = 1; x)
end
