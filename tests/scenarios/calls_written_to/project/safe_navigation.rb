self&.err ||= 1
self&.err &&= 1
self&.err += 1
Foo&.bar += 1
FOO&.bar += 1
foo&.bar += 1
foo.to_s&.bar += 1
[1]&.bar ||= 1
nil&.bar ||= 1
self&.x = 1
self&.respond_to ||= 1
for self&.z in a do b end
begin
  a
rescue => self&.err
  b
rescue Foo => foo&.err
  c
end
if self&.err ||= 1
  a
end
self&.err ||= 1 or b
(self&.err += 1)&.foo
Foo::Bar&.baz += 1
self&.a ||= self&.b ||= 1
