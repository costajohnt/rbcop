describe "a" do
  describe "x", type: :multisite do
  end
  it "x", type: :multisite do
    context("b", type: :multisite) { |x| 1 }
  end
  it "x", { type: :multisite, a: 1 } do
  end
  it "x", a: 1, type: :multisite do
  end
  it "x", :b, type: :multisite do
  end
  it("x", type: :multisite) { _1 }
  foo.it("x", type: :multisite) { 1 }
  RSpec.it("x", type: :multisite) { 1 }
  ::RSpec.it("x", type: :multisite) { 1 }
end
RSpec.describe "b", type: :multisite do
end
context "c" do
end
context("d", type: :multisite) { 1 }
context("e", type: :multisite) { 1 }.foo
