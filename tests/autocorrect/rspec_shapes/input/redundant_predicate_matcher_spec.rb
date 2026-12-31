RSpec.describe Foo do
  it 'a' do
    expect(foo).to be_match(/x/)
    expect(foo).to be_match('x')
    expect(foo).not_to be_match(bar)
    expect(foo).to be_exist(bar)
    expect(foo).to be_all(be_odd)
    expect(foo).to be_include(1)
    expect(foo).to be_start_with('a').and be_match(/b/)
    expect(foo).to be_exists(1)
  end
end
