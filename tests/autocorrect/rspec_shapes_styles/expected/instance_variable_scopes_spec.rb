RSpec.shared_context 'ctx' do
  def helper; @a; end
  before(:all) { @a = 1 }
  after { @a }
  prepend_before { @a }
  append_after { @a }
  specify { @a }
  example { @a }
  xit { @a }
  fit { @a }
  skip { @a }
  pending { @a }
  its(:x) { @a }
  let!("b") { @a }
  subject("c") do @a end
  foo.it { @a }
  self.it { @a }
  RSpec.it { @a }
  it { "#{@a}" }
  it { def nested(x = @a); end }
  def with_default(x = @a); x; end
  define_method(:dm) { @a }
  it { described_class.class_eval do @a end }
  it { klass&.module_eval { @a } }
  it { Class.new do @a end.new }
  it { Module.new(&-> { @a }) }
  it { ::Module.new { @a } }
  it { Foo::Class.new { @a } }
  it { Class.new { it { @a } } }
  it { @a ||= 1; @a += 1; @a }
  it { expect { @a }.to change { @b } }
  context 'inner' do
    def inner_helper; [1].each { @a }; end
    def inner_rescue; @a; rescue; @b; end
  rescue StandardError
    def in_rescue; @a; end
  end
  include_context 'x' do
    def inc; @a; end
  end
  it_behaves_like 'y' do
    def beh; @a; end
    def beh2; @a; end
  end
  it_behaves_like('z') { def nb; @a; end; _1 }
  describe('itblock') { def ib; @a; end; it }
  RSpec.describe Bar do
    def nested_group; @a; end
  end
  Foo.describe Bar do
    def other_recv; @a; end
  end
  it do
    context 'weird' do
      def deep; @a; end
    end
  end
  def outer
    def inner_def; @a; end
    @b
  end
  class << self
    def meta; @a; end
  end
  def obj.singleton; @a; end
  it('a', @meta) { }
  let("x#{@a}") { 1 }
  before { -> { @a }.call; lambda { @b }; proc { @c } }
end

RSpec.describe Foo do
  subject { @only_read }
  before { @assigned = 1 }
  it { @assigned }
  def m; @assigned; end
  controller { def index; @assigned; end }
end
