RSpec.describe Foo do
  it 'a' do
    expect(foo).to be
    expect(values).to all be(&:positive?)
    expect(values).to all(be(&:positive?))
    expect(foo).to be { |x| x.positive? }
    expect(foo).to be(&:positive?)
    expect(foo).to be(1, &:positive?)
    expect(foo).to be_a(Integer).and be(&:positive?)
    expect(foo).to be(&:odd?).or be(&:even?)
    expect(foo).to be_a(Integer) & be { true }
    expect(foo).to be_a(Integer) | all(be(&blk))
    expect(foo).not_to all be { _1 > 1 }
    expect(foo).to_not all be { it > 1 }
    expect(foo).to all(be(&:positive?), 2)
    expect(foo).to satisfy(&:positive?)
    expect(foo).to be do |x| x end
    expect(foo).to(be(&:a), be(&:b))
    expect(foo)&.to be(&:a)
    expect(foo).to all(&:a)
    expect(foo).to foo.and(be(&:x)) { }
    expect(foo).to all(all(be(&:x)))
    expect(foo).to self.be(&:x)
    expect(foo).to be(&:x).and
    expect(foo).to x&.and be(&:x)
    expect(foo).to be() { 1 }
    expect(foo).to be(1) { 1 }
  end
end
