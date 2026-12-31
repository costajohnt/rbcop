RSpec.describe Foo do
  let(:p) { 1 }
  it 'a' do
    p
    p()
    
    
    p(&blk)
    
    
    
    
    x = p
    expect(p).to eq(1)
    p.foo
    p if x
    self.p
    p { 1 }
    
    
    p; 
    foo(p)
  end
end
