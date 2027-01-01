module A
  foo do # note
    def a = 1
  end

  foo(1, 2) do # note
    def b = 1
  end

  foo 1 do |x| # note
    def c = 1
  end

  foo { # note
    def d = 1
  }

  foo do # note
    # Documented.
    def e = 1
  end

  foo do
    # Documented.
    def f = 1
  end

  foo.bar do # note
    def g = 1
  end

  foo(
    1
  ) do # note
    def h = 1
  end

  foo \
    do # note
    def i = 1
  end

  foo do # note
    # rubocop:disable Style/Foo
    def j = 1
  end

  foo do # note
    x = 1
    def k = x
  end
end
