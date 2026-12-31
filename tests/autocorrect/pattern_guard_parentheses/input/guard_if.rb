def m(foo, val)
  case val
  in { a: } if (foo == bar)
    a
  end
  case val
  in { a: } if (foo)
    a
  end
  case val
  in { a: } if (foo?)
    a
  end
  case val
  in { a: } if (!foo)
    a
  end
  case val
  in { a: } if (foo.bar(1))
    a
  end
  case val
  in { a: } if (foo.bar 1)
    a
  end
  case val
  in { a: } if (foo && baz)
    a
  end
  case val
  in { a: } if (foo or baz)
    a
  end
  case val
  in { a: } if (foo = 1)
    a
  end
  case val
  in { a: } if (foo.bar = 1)
    a
  end
  case val
  in { a: } if (foo.any? { |x| x })
    a
  end
  case val
  in { a: } if (foo rescue baz)
    a
  end
  case val
  in { a: } if (1)
    a
  end
  case val
  in { a: } if (not foo)
    a
  end
  case val
  in { a: } if (foo.bar += 1)
    a
  end
  case val
  in { a: } if (a in b)
    a
  end
  case val
  in { a: } if (foo ? 1 : 2)
    a
  end
  case val
  in { a: } if (yield)
    a
  end
  case val
  in { a: } if (yield 1)
    a
  end
  case val
  in { a: } if (defined? foo)
    a
  end
  case val
  in { a: } if (defined?(foo))
    a
  end
  case val
  in { a: } if (foo[1])
    a
  end
  case val
  in { a: } if (1..2)
    a
  end
  case val
  in { a: } if (-> { 1 })
    a
  end
  case val
  in { a: } if (@a)
    a
  end
  case val
  in { a: } if (A)
    a
  end
  case val
  in { a: } if (foo < 1)
    a
  end
  case val
  in { a: } if (!foo.bar(1))
    a
  end
  case val
  in { a: } if (foo; baz)
    a
  end
end
