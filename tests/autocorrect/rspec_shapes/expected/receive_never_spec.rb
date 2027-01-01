RSpec.describe Foo do
  it 'a' do
    expect(foo).not_to receive(:bar)
    expect(foo).not_to receive(:bar).with(1)
    expect_any_instance_of(Foo).not_to receive(:bar)
    is_expected.not_to receive(:bar)
    RSpec.expect(foo).to receive(:bar).never
    expect { foo }.to receive(:bar).never
    expect(foo).not_to(receive(:bar))
    allow(foo).to receive(:bar).never
    expect(foo).not_to receive(:bar).never
    ::RSpec.expect(foo).to receive(:bar).never
    expect.not_to receive(:bar)
    expect(foo).to receive(:bar).not_to(1)
    is_expected(1).to receive(:bar).never
    expect(foo) { }.to receive(:bar).never
  end
end
