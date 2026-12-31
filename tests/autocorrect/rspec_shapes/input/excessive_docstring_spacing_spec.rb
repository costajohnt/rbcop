RSpec.describe 'foo  bar' do
  it '  leading' do end
  it "has  \t tab\tescape" do end
  it "escaped \"quote\"  here" do end
  it %q(percent  literal) do end
  it %(percent  two) do end
  it 'split  ' \
     'parts' do end
  it "interp  #{foo}  bar" do end
  it "interp #{foo}  \n bar" do end
  it 'single \'quoted\'  esc' do end
  it 'back\slash  kept' do end
  it "uni\u00e9  code" do end
  it :sym do end
  it "plain  double" do end
  context '  nbsp  ' do end
  it "  #{foo}" do end
  it 'trailing ' do end
  it ' ' do end
  it "é  è" do end
  it "tab	here  x" do end
  it 'two' '  adjacent' do end
end
