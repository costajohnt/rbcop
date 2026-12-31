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
  before { c }
  include_examples 'y'
end

RSpec.describe Foo do
  before { a
b  }
  let(:x) { 1 }
  subject(:y) { 1 }
  it_behaves_like 'z'
end

RSpec.describe Foo do
  before do
    foo(<<~TEXT)
      text
    TEXT
b 
  end
end

RSpec.describe Foo do
  before { foo(<<~TEXT) }
    text
  TEXT
  before { b }
end

RSpec.describe Foo do
  before { a
foo(<<~TEXT) }
    text

c  }
    text
  TEXT
end

RSpec.describe Foo do
  before do
    a
    foo(<<~TEXT, <<~MORE)
      text
    TEXT
      more
    MORE
b
  
  end
end

RSpec.describe Foo do
  before { a }
  include_context('x') { let(:a) { 1 } }
  before { b }
end

RSpec.describe Foo do
  before { a
b  }
  let!(:x) { 1 }
  before { c }
end

RSpec.describe Foo do
  before { a

b
a   }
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
  before { a
b  }
  let!(:foo)
  include_examples
end

RSpec.describe Foo do
  before { a }
  let!(:foo, &blk)
  before { b }
end

RSpec.describe Foo do
  before { a
b  }
  include_examples('q') { _1 }
end

RSpec.describe Foo do
  after { a
b  }
  foo.include_context 'x'
end
