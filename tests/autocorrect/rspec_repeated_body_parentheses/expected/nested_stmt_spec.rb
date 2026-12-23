describe 'a' do
  if q
    (it { x }; it { y })
  end
end
describe 'b' do
  if q
    it { x }; it { y }
  end
end
