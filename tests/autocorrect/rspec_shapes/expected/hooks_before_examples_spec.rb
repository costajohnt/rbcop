RSpec.describe Foo do
  before { a
b  }
  it { is_expected.to be_ok }
end

RSpec.describe Foo do
  after { c }
  before { b
a  }
  it { is_expected.to be_ok }
end

RSpec.describe Foo do
  before { a
b  }
  include_examples 'x'
  context 'c' do
    before { d }
    it { x }
  end
end
