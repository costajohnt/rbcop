a&.b&.c&.d += 1
a&.b&.c&.d ||= 1
a&.b&.c += 1
a&.b&.c&.d = 1
a&.b&.c.d += 1
a.b&.c&.d&.e &&= 1
x.y ||= a&.b&.c
for a&.b&.c&.d in e do f end
begin
  a
rescue => a&.b&.c&.d
  b
end
a&.b&.c&.d[0] += 1
foo && foo.bar += 1
foo && foo.bar.baz ||= 1
foo && foo.bar = 1
foo.bar.baz += 1 if foo
foo.bar ||= foo.baz if foo
foo.bar = foo.baz if foo
