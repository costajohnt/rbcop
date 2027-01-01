RSpec.describe Foo do
  it 'a' do
    allow(Foo).to receive(:bar) { 'baz' }
    allow(Foo).to receive_message_chain(:bar, :baz) { 'qux' }
    allow(Foo).to receive_message_chain(:bar, :baz).and_return('qux')
    allow(Foo).to receive_message_chain(:bar, baz: 42)
    allow(Foo).to receive_message_chain(:bar, baz: 42) { 1 }
    allow(Foo).to receive_message_chain('bar.baz') { bar.baz }
    allow(Foo).to receive_message_chain { 1 }
    allow(Foo).to receive_message_chain.and_return(1)
    allow(Foo).to receive_messages(a: 1) { 2 }
    allow(Foo).to receive(:bar).and_return('baz')
    allow(Foo).to receive(:bar, :baz) { 1 }
    expect(Foo).to receive_message_chain(:a, :b).with(1) { 2 }
    allow(Foo).to receive_message_chain(:a, :b) do
      3
    end
    allow(Foo).to foo.receive_message_chain(:a) { 1 }
    allow(Foo).to receive_message_chain(:a, :b).and_return(1, 2)
    allow(Foo).to receive_message_chain(:a, :b).and_return(a: 1)
  end
end
