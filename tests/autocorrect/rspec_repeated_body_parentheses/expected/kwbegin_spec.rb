describe 'a' do
  begin; it { x }; it { y }; end
end
describe 'b' do
  it { x }; it { y }
end
