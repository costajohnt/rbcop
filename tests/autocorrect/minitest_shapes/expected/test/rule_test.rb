class RuleTest < Minitest::Test
  def test_a
    assert(a.include?(*b))
    assert(a.include?(b, c))
    assert(a.include?(&b))
    assert(a.include?(b: 1))
    assert_includes(a, { b: 1 })
    assert(a.include?(**b))
    assert_includes(a, b, 'msg')
    assert(a.respond_to?(:b, true))
    assert_respond_to(a, :b)
    assert_kind_of(B, a)
    refute_kind_of(B, a)
    refute(a.include?(b) { |x| x })
    assert_includes(self, b)
    refute(a.include?(b, &c))
    assert_includes(a, b)
  end

  def test_recv
    assert_nil(a)
    assert_nil(self)
    refute_nil(self)
    assert_nil(a)
    assert(instance_of?(A))
    refute(instance_of?(A))
    assert_instance_of(A, self)
    assert_instance_of(A, b)
    assert(match(/x/))
    assert(match?(/x/))
    refute(match(/x/))
    assert(equal?(b))
    refute(equal?(b))
    assert_same(a, b)
    assert_equal(object_id, b.object_id)
    assert_equal(a.object_id, object_id)
    refute_equal(object_id, b.object_id)
  end
end
