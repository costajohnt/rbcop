fab!(:user) { Fabricate(:user) }
fab!(:user) do
  Fabricate(:user)
end
fab!(:other) { Fabricate(:user) }
fab!("user") { Fabricate(:user) }
fab!(:user) { Fabricate(:user, a: 1) }
fab!(:user) { |x| Fabricate(:user) }
fab!(:user) { || Fabricate(:user) }
fab!(:user) { |;y| Fabricate(:user) }
fab!(:user) { Fabricate(:user); 1 }
fab!(:user) { (Fabricate(:user)) }
fab!(:user) { Fabricate :user }
fab! :user do Fabricate(:user) end
fab!(:user, 1) { Fabricate(:user) }
x.fab!(:user) { Fabricate(:user) }
fab!(:"user") { Fabricate(:user) }
fab!(:"user") { Fabricate(:other) }
fab!(:user) { Fabricate(:user) { 1 } }
fab!(:user) { }
fab!(:user) { X.Fabricate(:user) }
describe "x" do
  fab!(:a) { Fabricate(:b) } # c
end
fab!(:été) { Fabricate(:b) }
fab!(:a?) { Fabricate(:b!) }
