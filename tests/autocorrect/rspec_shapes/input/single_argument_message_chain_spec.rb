RSpec.describe Foo do
  it 'a' do
    allow(foo).to receive_message_chain(:bar)
    allow(foo).to receive_message_chain(:bar).and_return(1)
    allow(foo).to receive_message_chain('bar')
    allow(foo).to receive_message_chain('bar.baz')
    allow(foo).to receive_message_chain(bar: 42)
    allow(foo).to receive_message_chain bar: 42
    allow(foo).to receive_message_chain({ bar: 42 })
    allow(foo).to receive_message_chain 'bar' => 42
    allow(foo).to receive_message_chain('bar.baz' => 42)
    allow(foo).to receive_message_chain("a b": 42)
    allow(foo).to receive_message_chain(:'a b' => 42)
    allow(foo).to receive_message_chain(:a= => 42)
    allow(foo).to receive_message_chain(msg => 42)
    allow(foo).to receive_message_chain(CONST => 42)
    allow(foo).to receive_message_chain([:bar])
    allow(foo).to receive_message_chain([:bar, :baz])
    allow(foo).to receive_message_chain([])
    allow(foo).to receive_message_chain([chain])
    allow(foo).to receive_message_chain(%i[a b])
    allow(foo).to receive_message_chain(msg)
    allow(foo).to receive_message_chain(a: 1, b: 2)
    allow(foo).to receive_message_chain(**opts)
    allow(foo).to receive_message_chain(a: 1, **opts)
    allow(foo).to receive_message_chain(bar: 42) { 1 }
    allow(foo).to receive_message_chain(bar: 42).and_return(2)
    allow(foo).to receive_message_chain bar: <<~X
      text
    X
    foo.stub_chain(:bar)
    foo.stub_chain(bar: 1)
    foo.stub_chain bar: 1
    foo.stub_chain([:a])
    allow(foo).to receive_message_chain(1.5)
    allow(foo).to receive_message_chain(:"a.b")
    allow(foo).to receive_message_chain(bar:)
    allow(foo).to receive_message_chain("#{a}": 1)
    allow(foo).to receive_message_chain(&blk)
    allow(foo).to receive_message_chain(:[] => 1)
    allow(foo).to receive_message_chain(1 => 2)
  end
end
