def a
  raise
rescue => self.err
  1
rescue Foo => self::other
  2
rescue Bar => self&.third
  3
rescue Baz => self.Fourth
  4
rescue Qux => self.class
  5
rescue Quux => self[0]
  6
rescue Corge => other.err
  7
end

def b
  err = 1
  raise
rescue => self.err
  err
end

def c(x)
  for self.x in y do z end
  for self.a, self.b in y do z end
  self.e, f = 1, 2
  self.g += 1
  self.g ||= self.h
end
