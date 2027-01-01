RSpec.describe Foo do
  it 'a', a: true, 
     b: true do
  end
  it 'b', a: true, 
     b: 1, x: true do
  end
  it 'c', { a: true, 
            b: 1 } do
  end
  it 'd', { b: 1, 
            a: true } do
  end
  it 'e', b: 1,   
   
     a: true do
  end
  it 'f', a: true do end
  it 'g', { a: true } do end
  it 'h', a: true do end
  it 'i', a: true do
  end
  it 'j', b: true, a: true do
  end
end
