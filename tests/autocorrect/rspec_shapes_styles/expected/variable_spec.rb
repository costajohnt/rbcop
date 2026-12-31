RSpec.describe Foo do
  let('str') { 1 }
  let("sym") { 1 }
  let("camelCase") { 1 }
  let("in#{terp}") { 1 }
  let("dsym#{x}") { 1 }
  subject("userName") { 1 }
  let(foo) { 1 }
  let { 1 }
  let("a", &b)
  let!('bang') { 1 }
  subject('strSubject') { 1 }
  let("l1") { 1 }
  let("l2") { 1 }
  let("l3") { 1 }
  let("l4") { 1 }
  let("l5") { 1 }
  let("l6") { 1 }
end
