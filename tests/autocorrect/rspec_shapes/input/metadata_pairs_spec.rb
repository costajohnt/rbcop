RSpec.describe Foo do
  it 'a', a: true, 
     b: true do
  end
  it 'b', :x, a: true, 
     b: 1 do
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
  it 'h', :a, {} do end
  it 'i', :a, 

     {} do
  end
  it 'j', :a, :b, 
     :a, 
     :b do
  end
end
