describe 'a' do
  it 'x' do
    (a; b)
  end
  it 'y' do
    a; b
  end
  before { (a; b) }
  before { a; b }
  let(:q) { (a; b) }
end
