RSpec.describe UsersController do
  describe "#show" do
    describe "x" do end
  end
  describe "#show", :a, b: 1 do end
  describe "#show", "b" do end
  describe "#sh ow" do end
  describe "#show?" do end
  context "x" do end
  it "x" do end
  shared_examples("y") { describe "z" do end }
  shared_context("y") { describe("z") { 1 } }
  describe("#a#{b}") { 1 }
  describe("#it") { it }
  describe("#n") { _1 }
  describe { 1 }
  describe("#é") { 1 }
  describe("#a" "b") { 1 }
  foo { describe "z" do end }
end
describe Users_Controller do
 describe "x" do end
end
describe USERSCONTROLLER do end
describe "UsersController" do end
describe
describe {}
context ::UsersController do end
shared_examples("a") { describe UsersController do end }
foo.describe(UsersController) { }
