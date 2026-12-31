class SilentTest < Minitest::Test
  def test_a
    assert_silent {}
    assert_silent { a }
    assert_silent
    assert_silent(&b)
    assert_silent(1) {}
    assert_silent { || }
    assert_silent do
    end
    x = assert_silent
  end
end

assert_silent
