begin
  a
rescue X => ex
  log(ex)
end
b(ex)
ex = 1
c(ex)
