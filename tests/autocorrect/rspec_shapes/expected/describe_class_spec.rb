RSpec.describe 'Foo::Bar' do end
RSpec.describe '::Foo' do end
RSpec.describe 'Foo::' do end
RSpec.describe 'foo' do end
RSpec.describe 'Foo::bar' do end
RSpec.describe 'Foo::::Bar' do end
RSpec.describe ':::Foo' do end
RSpec.describe "Foo\nbar" do end
RSpec.describe "Foo\nbar::Baz" do end
RSpec.describe 'AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA a' do end
RSpec.describe 'Foo Bar' do end
RSpec.describe '' do end
RSpec.describe 'Foo:Bar' do end
RSpec.describe 'Föo' do end
RSpec.describe 'Foo::Bär' do end
RSpec.describe 'Foo::Bar::' do end
RSpec.describe '::Foo::' do end
