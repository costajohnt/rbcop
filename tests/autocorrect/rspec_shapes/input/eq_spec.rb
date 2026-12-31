RSpec.describe Foo do
  it 'a' do
    expect(foo).to be == 1
    expect(foo).to be ==1
    expect(foo).to be ==
      1
    expect(foo).to be == { a: 1 }
    expect(foo).to be ==({ a: 1 })
    expect(foo).to be == {}
    expect(foo).to be == [1]
    expect(foo).to be ==[1]
    expect(foo).to be == (1)
    expect(foo).to be ==(1)
    expect(foo).to be.==(1)
    expect(foo).to be.== 1
    expect(foo).to(be == { a: 1 })
    expect(foo).to be ==<<~X
      text
    X
    expect(foo).to be == <<~X
      text
    X
    expect(foo).to be ==:sym
    expect(foo).to be ==
      { a: 1 }
    expect(foo).not_to be =={ a: 1 }
    expect(foo).to be == foo { 1 }
    expect(foo).to be=={ a: 1 }.merge(b)
    expect(foo).to be == # why
      2
  end
end
