class MoreTest < Minitest::Test
  def test_a
    foo(a:

        assert(b))
    { a:

        assert(b) }
    { 1 =>

        assert(b),
      2 => assert(c),
      **d,
      3 => assert(e) }
    [
      assert(b),
      1,

      assert(c),
      assert(d) { e }
    ]
    x = [a,

         assert(b)]
    %w[a
       b]

    assert(b)
    [*a,

     assert(b)]
    x[0], y =
      1,

      assert(b)
    foo rescue
      assert(b)
  end
end
class LambdaTest < Minitest::Test
  def test_a
    foo

    -> { assert(b) }
    foo

    ->(x) { assert(b) }
    foo

    lambda { assert(b) }
    foo
    -> { a; assert(b) }
    foo
    -> { assert _1 }
    foo
    -> { assert it }
    foo
    bar(-> { assert(b) })
    x = 1
    y = -> { assert(b) }
    foo
    -> { refute 1 }.call
    super { assert(b) }
    assert(c)
    super(1) { assert(b) }
    assert(c)
    super(1) { b }

    assert(c)
    -> { a; assert(b) }
    assert(c)
    foo { assert _1 }

    assert(c)
    [1,

     -> { assert(b) }]
    A::B ||= assert(b)
    foo(assert(b)).x += 1
    foo rescue 1

    assert(c)
  end
end
