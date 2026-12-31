def m(foo, val)
  case val
  in { a: } unless (foo == bar)
    a
  end
  case val
  in { a: } unless (foo)
    a
  end
  case val
  in { a: } unless (foo?)
    a
  end
  case val
  in { a: } unless (!foo)
    a
  end
  case val
  in { a: } unless (foo.bar(1))
    a
  end
  case val
  in { a: } unless (foo.bar 1)
    a
  end
  case val
  in { a: } unless (foo && baz)
    a
  end
  case val
  in { a: } unless (foo or baz)
    a
  end
  case val
  in { a: } unless (foo = 1)
    a
  end
  case val
  in { a: } unless (foo.bar = 1)
    a
  end
  case val
  in { a: } unless (foo.any? { |x| x })
    a
  end
  case val
  in { a: } unless (foo rescue baz)
    a
  end
  case val
  in { a: } unless (1)
    a
  end
  case val
  in { a: } unless (not foo)
    a
  end
  case val
  in { a: } unless (foo.bar += 1)
    a
  end
  case val
  in { a: } unless (a in b)
    a
  end
  case val
  in { a: } unless (foo ? 1 : 2)
    a
  end
  case val
  in { a: } unless (yield)
    a
  end
  case val
  in { a: } unless (yield 1)
    a
  end
  case val
  in { a: } unless (defined? foo)
    a
  end
  case val
  in { a: } unless (defined?(foo))
    a
  end
  case val
  in { a: } unless (foo[1])
    a
  end
  case val
  in { a: } unless (1..2)
    a
  end
  case val
  in { a: } unless (-> { 1 })
    a
  end
  case val
  in { a: } unless (@a)
    a
  end
  case val
  in { a: } unless (A)
    a
  end
  case val
  in { a: } unless (foo < 1)
    a
  end
  case val
  in { a: } unless (!foo.bar(1))
    a
  end
  case val
  in { a: } unless (foo; baz)
    a
  end
end
