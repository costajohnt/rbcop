RSpec.describe "a" do
  [1].each { |x| it("a") { x } }
  [1].each do |x|
    context "a" do
      it "b" do
      end
    end
  end
  [1].map { it "c" }
  [1].foo { it "c" }
  foo.each_bar { specify { 1 } }
  loop { xit "a" }
  while x do it "a"; end
  until x do RSpec.context("x") { 1 }; end
  for a in b do ::RSpec.describe("x") { it "y" do end } end
  it("z") while x
  begin; it "z"; end until x
  3.times.with_index { |a| it "a" }
  1.step(2) { fit "a" }
  [1].product([2]) { it "a" }
  [1].each { def x; it "a"; end }
  [1].each { Class.new { it "a" } }
  [1].each { class X; it "a"; end }
  [1].each { module X; it "a"; end }
  [1].each { class << self; it "a"; end }
  it "run" do
    [1].each { it "a" }
  end
  before { [1].each { describe "a" } }
  let(:x) { [1].each { it "a" } }
  subject { [1].each { it "a" } }
  [1].each { it }
  [1].each { let(:x) { 1 } }
  [1].each { shared_examples("a") { it "b" } }
  [1].each { include_examples "a" }
  [1].each { x.it "a" }
  [1].each { RSpec&.it "a" }
  [1].each { foo(it("a")) }
  [1].each(it("a")) { 1 }
  each { it "a" }
  super { it "a" }
  [1].each(&-> { it "a" })
  %w[a].each { _1; it "a" do end }
  %w[a].each { |x| skip "x"; pending "y"; example("a") { 1 } }
  [1].each { if x then it "a" end }
  a.combination(2) { feature "b" }
  [1].all? { it "a" }
  [1].tally { it "a" }
end
