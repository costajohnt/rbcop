RSpec.describe Foo do
  it 'a', :a, :b do
  end
  it 'b', :x, :a, 
     b: 1 do
  end
  it 'c', :a, {             b: 1 } do
  end
  it 'd', :a, { b: 1 } do
  end
  it 'e', :a, b: 1 do
  end
  it 'f', :a do end
  it 'g', :a do end
  it 'h', :a do end
  it 'i', :a do
  end
  it 'j', :a, :b do
  end
end
