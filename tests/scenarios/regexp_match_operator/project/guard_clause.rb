def a(line)
  if /(?<sp>a)/ =~ line
    new(sp)
  end
end

def b(line)
  if %r<(?<sp>a)> =~ line
    new(1)
  end
end

def c(line)
  if (sp = line)
    new(sp)
  end
end

def d(line)
  if line in { sp: }
    new(sp)
  end
end

def e(line)
  if (sp, b = line)
    new(sp)
  end
end

def f(line)
  if /(?<sp>a)/ =~ (x = line)
    new(x)
  end
end

def g(line)
  if (case line; in [sp] then x = sp end)
    new(sp)
  end
end

def h(line, sp)
  if (sp = line)
    foo(1) in ^sp
  end
end
