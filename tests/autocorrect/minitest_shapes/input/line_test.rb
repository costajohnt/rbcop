class LineTest < Minitest::Test
  def test_a
    foo
    assert a
    x = 1
    assert_equal 1, x
    foo(assert(a), assert(b))
    foo bar,
        assert(b)
    foo bar,
        assert_raises(B) { c }
    foo.bar(baz,
            assert(b))
    a[1,
      assert(b)]
    a[1,
      assert(b)] += 1
    a[1,
      assert(b)] ||= 1
    a[1,
      assert(b)] = 1
    [1,
     assert(b)]
    super 1,
          assert(b)
    yield 1,
          assert(b)
    return 1,
           assert(b)
    foo
      .must_equal 1
    foo.bar(1,
            _(a).must_equal(1))
    foo&.bar(1,
             assert(b))
    foo(1,
        assert(b)) { c }
    foo(1) do
      assert b
    end
    (foo
     assert b)
    a = foo ||
        assert(b)
    foo(1) { d
             assert b }
  end
end
