foo { |a| a }.err += 1
foo { |a| a }.err ||= 1
foo { |a| a }.err &&= 1
foo { |a| a }&.err ||= 1
foo { |a| a }::err ||= 1
foo { |a| a }.err = 1
foo { |a| a }.err, b = 1, 2
foo { |a| a }
  .err += 1
foo { |a|
  a
}.err += 1
foo { |a| a } .
  err += 1
for foo { |a| a }.err in b do c end
begin
  a
rescue => foo { |x| x }.err
  b
end
-> { 1 }.err += 1
foo { <<~A }.err += 1
  a
A
