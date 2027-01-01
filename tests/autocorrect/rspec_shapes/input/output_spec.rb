RSpec.describe Foo do
  let(:p) { 1 }
  it 'a' do
    p
    p()
    p 1
    p(1)
    p(&blk)
    puts
    print
    pp
    ap
    x = p
    expect(p).to eq(1)
    p.foo
    p if x
    self.p
    p { 1 }
    pretty_print
    $stdout.write
    p; p 2
    foo(p)
  end
end
