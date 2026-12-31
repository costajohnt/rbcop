describe 'x' do
  it 'y' do
    _(a).must_equal({a: 1})
    _(a).must_equal({a: 1})
    _(a).must_equal({a: 1, b: 2})
    _(a).must_equal(b)
    _(a).must_equal b
    _(a).must_equal(b.c(1))
    _(a).wont_equal({a: 1, **b})
    _(a).must_be_same_as({a: 1})
    _(a).wont_be_same_as({'a' => 1})
    _(a)&.must_equal({a: 1})

    _(a).must_equal({ a: 1 })
    _(a).must_equal({ a: 1 }, 'm')
    _(a).must_equal(1, a: 1)
    _(a).must_include(a: 1)
    must_equal(a: 1)
    _(a).must_equal({a: 1}) { }
    _(a).must_equal(
      {a: 1,
      b: 2}
    )
    _(a).must_equal(a: 1, &blk)
    _(a).must_equal({a:})
    _(a).must_equal({a: 1})
  end
  def anon(**) = _(a).must_equal({**})
end
