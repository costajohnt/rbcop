class EnsureTest < Minitest::Test
  def test_a
    skip 'x' if c

    assert 1
  ensure
    foo
  end

  def test_b
    skip 'x'

    assert 1
  ensure
  end

  def test_c
    skip 'x'

    assert 1
  ensure
    if a
      foo
    end
  end

  def test_d
    skip 'x' if a

    assert 1
  ensure
    foo if a
  end

  def test_e
    skip 'x' unless a

    assert 1
  ensure
    foo unless a
  end

  def test_f
    skip 'x' unless a

    assert 1
  ensure
    foo if a
  end

  def test_g
    skip 'x' if a

    assert 1
  ensure
    foo if b
  end

  def test_h
    skip 'x'

    assert 1
  ensure
    foo if a
    bar
  end

  def test_i
    skip 'x'
  ensure
    foo if a
  end

  def test_j
    a ? skip('x') : b

    assert 1
  ensure
    foo if a
  end

  def test_k
    if z
      begin
        skip 'x'

        assert 1
      ensure
        foo if z
      end
    end
  end
end
