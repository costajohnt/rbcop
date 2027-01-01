RSpec.describe Foo do
  it_behaves_like('a duck') { let(:color) { :green } }
  it_behaves_like('a duck') { let(:color) { :green } }
  it_behaves_like('a duck') { let(:color) { :blue } }
  it_behaves_like 'a duck'
  include_examples 'a duck'
  it_behaves_like 'a duck' do
    let(:color) { :green }
  end
  it_should_behave_like('a duck') { |x| let(:color) { :green } }
  it_behaves_like('a duck') { |x| let(:color) { :green } }
  it_behaves_like('a duck') { }
  it_behaves_like('a duck') { }
  it_behaves_like('b', 1) { _1 }
  it_behaves_like('b', 1) { _1 }
  it_behaves_like('b', 1) { it }
  it_behaves_like('b', 1) { it }
  it_behaves_like('b', 1.0) { it }
  it_behaves_like('c', foo) { 1 }
  it_behaves_like('c', foo) { 1 }
  include_examples
  include_examples
  it_behaves_like('d') { 1 }
  it_behaves_like('d') { 1.0 }
  it_behaves_like('d', &blk)
  it_behaves_like('d', &blk)
  it_behaves_like('e') { foo; bar }
  it_behaves_like('e') do
    foo
    bar
  end
  include_context('f') { 1 }
  include_context('f') { 1 }
  it_behaves_like('g') { |a| a }
  it_behaves_like('g') { |b| b }
  it_behaves_like('h') { _1 + _2 }
  it_behaves_like('h') { _1 + _2 }
  it_behaves_like('h') { _1 }
end

RSpec.describe Foo do
  context 'x' do
    it_behaves_like('a') { let(:a) { 1 } }
  end
  it_behaves_like('a') { let(:a) { 1 } }
  it_behaves_like('a') { let(:a) { 1 } }; it_behaves_like('a') { let(:a) { 1 } }
end
