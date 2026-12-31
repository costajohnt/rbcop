RSpec.describe "a", type: :system do
end
describe "a", system: true do
end
describe "a", system: true, type: :system, js: true do
end
describe "a", js: true, system: true do
end
describe "a", :x, js: true, type: :system, time: false do
end
describe "a", { type: :system } do
end
describe "a", { js: true, type: :system } do
end
describe "a", {js: true, type: :system, b: 1} do
end
describe "a",
         js: true,
         type: :system,
         b: 2 do
end
describe "a",
         {
           js: true,
           type: :system,
           b: 2,
         } do
end
describe("a", type: :system) { 1 }
describe(type: :system) { 1 }
describe "a", type: :system, **opts do
end
describe "a", **opts, type: :system, b: 1 do
end
::RSpec.describe "a", type: :system do
end
RSpec&.describe "a", type: :system
RSpec.describe "a", type: :system
describe "a", "type": :system, "system": true, :b => 1 do
end
describe "a", type: :system, &blk
describe "é", ü: 1,
  type: :system, é: 2 do
end
describe "a" , type: :system do
end
describe "a",
  type: :system do
end
context "a", type: :system do
end
