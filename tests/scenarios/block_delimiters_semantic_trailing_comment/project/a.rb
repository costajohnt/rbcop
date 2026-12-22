def a
  [1].each { |c|
    foo c
  }
  # TODO
end

def b
  [1].each { |c|
    foo c
  } # trailing
end

def c
  [1].each { |c|
    foo c
  }
  # one
  # two } end
end

def d
  [1].each { |c|
    foo c
  }
  # not last
  bar
end

z = begin
  y.map { |c|
    foo c
  }
  # t
end

foo do
  y.each { |c|
    bar c
  }
  # t
end

def e
  [1].each { |c|
    foo c
  }
=begin
block comment
=end
end

def f
  [1].map do |c|
    foo c
  end
  # TODO
end

def g
  [1].each { |c|
    foo c
  }
  # TODO
rescue Foo
  1
end

class H
  foo.each { |c|
    foo c
  }
  # TODO
end

foo.each { |c|
  foo c
}
# end of file
