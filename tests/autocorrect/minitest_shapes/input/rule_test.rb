class RuleTest < Minitest::Test
  def test_a
    assert(a.include?(*b))
    assert(a.include?(b, c))
    assert(a.include?(&b))
    assert(a.include?(b: 1))
    assert(a.include?({ b: 1 }))
    assert(a.include?(**b))
    assert(a.include?(b), 'msg')
    assert(a.respond_to?(:b, true))
    assert(a.respond_to?(:b))
    assert(a.is_a?(B))
    refute(a.kind_of?(B))
    refute(a.include?(b) { |x| x })
    assert(include?(b))
    refute(a.include?(b, &c))
    assert(a&.include?(b))
  end

  def test_recv
    assert_equal(nil, a)
    assert(nil?)
    refute(nil?)
    assert(a.nil?)
    assert(instance_of?(A))
    refute(instance_of?(A))
    assert_equal(A, self.class)
    assert_equal(A, b.class)
    assert(match(/x/))
    assert(match?(/x/))
    refute(match(/x/))
    assert(equal?(b))
    refute(equal?(b))
    assert(a.equal?(b))
    assert_equal(object_id, b.object_id)
    assert_equal(a.object_id, object_id)
    refute_equal(object_id, b.object_id)
  end
end
