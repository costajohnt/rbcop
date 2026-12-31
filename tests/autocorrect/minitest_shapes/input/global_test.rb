describe 'x' do
  it 'y' do
    -> { a }.must_raise B
    ->(x) { a }.must_raise B
    -> {}.must_raise B
    -> do
      a
    end.must_raise B
    lambda { a }.must_raise B
    lambda {}.must_be_silent
    lambda do |x|
      a
      b
    end.must_output 'x'
    proc { a }.must_raise B
    proc {}.must_raise B
    Proc.new { a }.must_raise B
    ::Proc.new { a }.must_raise B
    Proc.new {}.must_raise B
    -> { _1 }.must_raise B
    lambda { it }.must_raise B
    proc { _1 }.must_raise B
    foo { a }.must_raise B
    foo.lambda { a }.must_raise B
    lambda(&x).must_raise B
    -> { a rescue b }.must_raise B
    lambda do
      a
    rescue
      b
    end.must_raise B
    -> { # note
      a
    }.must_throw :x
    -> { a }.must_equal 1
    a.must_equal 1
    a.wont_be_nil
    a&.must_equal 1
    expect(a).must_equal 1
    value { a }.must_raise B
    lambda { |x; y| a }.must_raise B
  end
end
