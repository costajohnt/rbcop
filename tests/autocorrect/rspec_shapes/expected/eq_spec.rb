RSpec.describe Foo do
  it 'a' do
    expect(foo).to eq 1
    expect(foo).to eq(1)
    expect(foo).to eq(
      1)
    expect(foo).to eq({ a: 1 })
    expect(foo).to eq(({ a: 1 }))
    expect(foo).to eq({})
    expect(foo).to eq [1]
    expect(foo).to eq([1])
    expect(foo).to eq (1)
    expect(foo).to eq((1))
    expect(foo).to eq(1)
    expect(foo).to eq 1
    expect(foo).to(eq({ a: 1 }))
    expect(foo).to eq(<<~X)
      text
    X
    expect(foo).to eq <<~X
      text
    X
    expect(foo).to eq(:sym)
    expect(foo).to eq(
      { a: 1 })
    expect(foo).not_to eq({ a: 1 })
    expect(foo).to eq foo { 1 }
    expect(foo).to eq({ a: 1 }.merge(b))
    expect(foo).to eq( # why
      2)
  end
end
