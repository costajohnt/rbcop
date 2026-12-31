RSpec.describe MyController do
  controller do
    def index
      render json: @resource
    end
  end

  before { @foo = 1 }
  it { expect(@foo).to eq(1) }
  let(:a) { @foo }
  subject { @foo }
  subject!(:b) { @foo }
  around { |ex| @foo; ex.run }

  def helper
    @foo
  end

  def self.class_helper
    @foo
  end

  private def priv
    @foo
  end

  @group_level

  foo { @in_other_block }

  it do
    Module.new { @in_module }
    Class.new { def x; @in_class; end }
    Class.new(Base) { @in_class_body }
    Foo.class_eval { @evald }
    Foo.module_eval { @evald }
    Struct.new(:a) { @in_struct }
    foo { @nested_in_example }
    ::Class.new { @cbase }
    def inner; @inner_def; end
    -> { @lambda }
    proc { @proc }
    [1].each { _1 + @numblock }
    [1].each { it + @itblock }
    Class&.new { @csend }
    class_eval { @bare_eval }
  end

  matcher :be_x do
    match { |a| @matcher_ivar == a }
  end

  RSpec::Matchers.define :be_y do
    match { |a| @matcher_ivar == a }
  end

  class Dummy
    def x; @dummy; end
  end

  context 'nested' do
    def nested_helper; @foo; end
    (def paren; @foo; end)
    it { @foo }
  end

  shared_examples 'x' do
    def shared_helper
      @foo
    end
  end

  it_behaves_like 'x' do
    def included_helper; @foo; end
    let(:z) { @foo }
  end

  specify(@arg) { 1 }
  it { Class.new { before { @weird } } }
  it { Module.new do let(:q) { @q } end }
  before do
    Class.new do
      define_method(:x) { @dm }
    end
  end
  begin
    def in_kwbegin; @foo; end
  end
  let(:blk, &-> { @foo })
  it { |ex = @default| 1 }
  context('numbered') { def nb; @foo; end; _1 }
  if x
    def in_if; @foo; end
  end
  @recv.each { 1 }
  it(@it_arg) { 1 }
end

RSpec.describe Foo do
  def only_method
    @foo
  end
end

RSpec.describe Foo do
  (def paren_only; @foo; end)
end

RSpec.describe Foo do
  ((def paren_twice; @foo; end))
end

RSpec.describe Foo do
  (def p1; @foo; end; def p2; @foo; end)
end

RSpec.describe Foo do
  def a; @foo; end
  def b; @foo; end
rescue StandardError
  nil
end

module Wrap
  describe Foo do
    it { @foo }
    def m; @foo; end
  end
end
