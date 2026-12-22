def a(obj)
  obj.foo
  obj&.bar += 1
  obj&.bar ||= 1
end

def b(obj)
  obj&.bar += 1
  obj&.bar
end

def c(obj)
  obj.foo += 1
  obj&.bar
end

def d(obj)
  obj.foo = 1
  obj&.bar &&= obj&.baz
end

def e(obj)
  obj.foo += obj&.bar
end

def f(obj)
  if obj
    obj&.bar += 1
  end
end

def g(obj)
  obj.foo
  raise
rescue => obj&.err
  obj&.bar
end

def h(obj)
  foo(obj.bar).baz ||= 1
  obj&.bar
end

def i(obj)
  raise
rescue => obj.err
  obj&.bar
end

def j(obj)
  x.y += obj.foo
  obj&.bar ||= 1
end

def k(obj)
  for obj.foo in x do obj&.bar end
  obj.foo, a = 1, 2
  obj&.bar
end
