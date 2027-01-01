describe 'a' do
  (it { x }; it { y })
rescue
  1
end
describe 'b' do
  it { x }; it { y }
rescue
  1
end
