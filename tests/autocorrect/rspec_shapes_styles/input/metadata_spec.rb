RSpec.describe Foo, :a,
  :a do
end

RSpec.describe Foo, :a, 
  :a do
end

RSpec.describe Foo, :b, 
  {} do
end

RSpec.describe Foo, :b,
  {} do
end

RSpec.describe Foo, 
  a: true do
end

RSpec.describe Foo, :x, 
  a: true, 
  b: true do
end

RSpec.describe Foo, :a, :b do
  it 'x', :c,
     :d do
  end
  it 'y', :c do end
  it 'z', :c, d: 1 do end
  it 'w', :c, {} do end
  it 'v', :c, :d, e: true do end
  it('u', :c, :d) { }
  it 'last own line',
     :c,
     :d do
  end
  it 'ambiguous', :c, foo do end
  it 'quoted', :'a b', :c do end
  it 'q2', :c, :'a b' do end
  before(:each, :m) { }
  before :each, :m, 
         :n do
  end
  it 't', :c, 	
     :c do
  end
  it 'comment', :c, # why
     :c do
  end
  it 'cont', :c, \
     :c do
  end
end

RSpec.configure do |config|
  config.before(:each, :a, :b) { }
  config.before :each, :a, 
    :a
  config.after(:each, :a, {})
  config.around(:each, :a, &blk)
end
