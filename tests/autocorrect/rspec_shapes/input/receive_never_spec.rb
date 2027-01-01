RSpec.describe Foo do
  it 'a' do
    expect(foo).to receive(:bar).never
    expect(foo).to receive(:bar).with(1).never
    expect_any_instance_of(Foo).to receive(:bar).never
    is_expected.to receive(:bar).never
    RSpec.expect(foo).to receive(:bar).never
    expect { foo }.to receive(:bar).never
    expect(foo).to(receive(:bar).never)
    allow(foo).to receive(:bar).never
    expect(foo).not_to receive(:bar).never
    ::RSpec.expect(foo).to receive(:bar).never
    expect.to receive(:bar).never
    expect(foo).to receive(:bar).never.and_return(1)
    is_expected(1).to receive(:bar).never
    expect(foo) { }.to receive(:bar).never
  end
end
