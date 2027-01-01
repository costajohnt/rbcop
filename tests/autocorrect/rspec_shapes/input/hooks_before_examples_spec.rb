RSpec.describe Foo do
  before { a }
  it { is_expected.to be_ok }
  before { b }
end

RSpec.describe Foo do
  it { is_expected.to be_ok }
  before { a }
  before { b }
  after { c }
end

RSpec.describe Foo do
  before { a }
  include_examples 'x'
  before { b }
  context 'c' do
    it { x }
    before { d }
  end
end
