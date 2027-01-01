RSpec.describe Foo do
  it 'a' do
    instance_double('Foo')
    instance_double('Foo::Bar', a: 1)
    instance_double('::Foo')
    instance_double('foo')
    instance_double('Foo bar')
    instance_double('Foo; system("x")')
    instance_double('Foo::bar')
    instance_double('')
    class_double("Foo\n")
    class_double('Foo::')
    object_double('Föö')
    instance_spy('Foo2_3')
    instance_double("Foo\nBar")
  end
end
