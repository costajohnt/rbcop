class ReturnTest < Minitest::Test
  def test_a
    return
  end

  def test_b
    def helper
      return
    end
    return if x
    foo { return }
    foo { def z; return; end }
    -> { return }
  end

  def test_c
    def self.zed
      return 1
    end

    assert true
  end

  def helper
    def test_inner
      return 1
    end
  end

  test 'x' do
    return
  end

  define_method(:q) { def test_q; return; end }
end
