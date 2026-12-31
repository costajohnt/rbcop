describe 'x' do
  it 'y' do
    _ { a }.must_raise B
    _ { a }.must_raise B
    _ {}.must_raise B
    _ do
      a
    end.must_raise B
    _ { a }.must_raise B
    _ {}.must_be_silent
    _ do |x|
      a
      b
    end.must_output 'x'
    _ { a }.must_raise B
    _ {}.must_raise B
    _ { a }.must_raise B
    _ { a }.must_raise B
    _ {}.must_raise B
    _ { -> { _1 } }.must_raise B
    _ { lambda { it } }.must_raise B
    _ { proc { _1 } }.must_raise B
    _ { foo { a } }.must_raise B
    _ { a }.must_raise B
    _ { lambda(&x) }.must_raise B
    _ { a rescue b }.must_raise B
    _ do
      a
    rescue
      b
    end.must_raise B
    _ { # note
      a
    }.must_throw :x
    _(-> { a }).must_equal 1
    _(a).must_equal 1
    _(a).wont_be_nil
    a&.must_equal 1

    expect(a).must_equal 1
    value { a }.must_raise B
    _ { |x; y| a }.must_raise B
  end
end
