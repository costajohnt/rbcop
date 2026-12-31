RSpec.describe Foo do
  before { a }
  let!(:x) { 1 }
  before { b }
end

RSpec.describe Foo do
  before { a }
  subject!(:x) { 1 }
  before { b }
end

RSpec.describe Foo do
  before { a }
  include_context 'x'
  before { b }
  include_examples 'y'
  before { c }
end

RSpec.describe Foo do
  before { a }
  let(:x) { 1 }
  subject(:y) { 1 }
  it_behaves_like 'z'
  before { b }
end

RSpec.describe Foo do
  before do
    foo(<<~TEXT)
      text
    TEXT
  end
  before { b }
end

RSpec.describe Foo do
  before { foo(<<~TEXT) }
    text
  TEXT
  before { b }
end

RSpec.describe Foo do
  before { a }
  before { foo(<<~TEXT) }
    text
  TEXT
  before { c }
end

RSpec.describe Foo do
  before do
    a
    foo(<<~TEXT, <<~MORE)
      text
    TEXT
      more
    MORE
  end
  before do
    b
  end
end

RSpec.describe Foo do
  before { a }
  include_context('x') { let(:a) { 1 } }
  before { b }
end

RSpec.describe Foo do
  before { a }
  before { b }
  let!(:x) { 1 }
  before { c }
end

RSpec.describe Foo do
  before { a }
  before { a }
  before {}
  before { b }
end

RSpec.describe Foo do
  before {}
  before { b }
end

RSpec.describe Foo do
  if x
    before { a }
  else
    let!(:foo) { 1 }
  end
  before { b }
end

RSpec.describe Foo do
  before { a }
  let!(:foo)
  include_examples
  before { b }
end

RSpec.describe Foo do
  before { a }
  let!(:foo, &blk)
  before { b }
end

RSpec.describe Foo do
  before { a }
  include_examples('q') { _1 }
  before { b }
end

RSpec.describe Foo do
  after { a }
  foo.include_context 'x'
  after { b }
end
