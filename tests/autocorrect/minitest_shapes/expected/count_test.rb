class T1Test < Minitest::Test
  def test_a
    foo(assert(a), assert(b))

    assert 1
    assert 2
    assert 3
  end
end
class T2Test < Minitest::Test
  def test_a
    foo(1) { assert b }
    assert 1
    assert 2
    assert 3
  end
end
class T3Test < Minitest::Test
  def test_a
    a[1, assert(b)]

    assert 1
    assert 2
    assert 3
  end
end
class T4Test < Minitest::Test
  def test_a
    a[1, assert(b)] += 1

    assert 1
    assert 2
    assert 3
  end
end
class T5Test < Minitest::Test
  def test_a
    a[1, assert(b)] ||= 1

    assert 1
    assert 2
    assert 3
  end
end
class T6Test < Minitest::Test
  def test_a
    a[1, assert(b)] = 1

    assert 1
    assert 2
    assert 3
  end
end
class T7Test < Minitest::Test
  def test_a
    [1, assert(b)]

    assert 1
    assert 2
    assert 3
  end
end
class T8Test < Minitest::Test
  def test_a
    super 1, assert(b)

    assert 1
    assert 2
    assert 3
  end
end
class T9Test < Minitest::Test
  def test_a
    yield 1, assert(b)

    assert 1
    assert 2
    assert 3
  end
end
class T10Test < Minitest::Test
  def test_a
    skip

    assert 1
    assert 2
    assert 3
  end
end
class T11Test < Minitest::Test
  def test_a
    _(foo).must_equal 1
    assert 1
    assert 2
    assert 3
  end
end
class T12Test < Minitest::Test
  def test_a
    foo&.bar(1, assert(b))

    assert 1
    assert 2
    assert 3
  end
end
class T13Test < Minitest::Test
  def test_a
    foo&.bar(1) { assert(b) }
    assert 1
    assert 2
    assert 3
  end
end
class T14Test < Minitest::Test
  def test_a
    foo(1, assert(b)) { c }

    assert 1
    assert 2
    assert 3
  end
end
class T15Test < Minitest::Test
  def test_a
    assert_raises(B) { c }
    assert 1
    assert 2
    assert 3
  end
end
class T16Test < Minitest::Test
  def test_a
    assert_raises(B) { assert 1 }
    assert 1
    assert 2
    assert 3
  end
end
class T17Test < Minitest::Test
  def test_a
    a = foo || assert(b)

    assert 1
    assert 2
    assert 3
  end
end
class T18Test < Minitest::Test
  def test_a
    x = assert(b)
    assert 1
    assert 2
    assert 3
  end
end
class T19Test < Minitest::Test
  def test_a
    x += assert(b)
    assert 1
    assert 2
    assert 3
  end
end
class T20Test < Minitest::Test
  def test_a
    x ||= assert(b)
    assert 1
    assert 2
    assert 3
  end
end
class T21Test < Minitest::Test
  def test_a
    @x ||= assert(b)
    assert 1
    assert 2
    assert 3
  end
end
class T22Test < Minitest::Test
  def test_a
    a.b ||= assert(b)
    assert 1
    assert 2
    assert 3
  end
end
class T23Test < Minitest::Test
  def test_a
    a.b += assert(b)
    assert 1
    assert 2
    assert 3
  end
end
class T24Test < Minitest::Test
  def test_a
    a[1] ||= assert(b)
    assert 1
    assert 2
    assert 3
  end
end
class T25Test < Minitest::Test
  def test_a
    A ||= assert(b)
    assert 1
    assert 2
    assert 3
  end
end
class T26Test < Minitest::Test
  def test_a
    x, y = assert(b), assert(c)

    assert 1
    assert 2
    assert 3
  end
end
class T27Test < Minitest::Test
  def test_a
    x, y = assert(b)
    assert 1
    assert 2
    assert 3
  end
end
class T28Test < Minitest::Test
  def test_a
    x = y = assert(b)
    assert 1
    assert 2
    assert 3
  end
end
class T29Test < Minitest::Test
  def test_a
    a.b = assert(b)

    assert 1
    assert 2
    assert 3
  end
end
class T30Test < Minitest::Test
  def test_a
    a[1] = assert(b)

    assert 1
    assert 2
    assert 3
  end
end
class T31Test < Minitest::Test
  def test_a
    -> { assert(b) }
    assert 1
    assert 2
    assert 3
  end
end
class T32Test < Minitest::Test
  def test_a
    assert(b) { |x = assert(1)| assert 2 }
    assert 1
    assert 2
    assert 3
  end
end
class T33Test < Minitest::Test
  def test_a
    foo(assert(b)).bar { assert 2 }
    assert 1
    assert 2
    assert 3
  end
end
class T34Test < Minitest::Test
  def test_a
    _(a).must_equal(assert(b))
    assert 1
    assert 2
    assert 3
  end
end
