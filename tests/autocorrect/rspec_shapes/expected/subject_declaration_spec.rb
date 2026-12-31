RSpec.describe Foo do
  subject { 1 }
  subject do 1 end
  subject! do 1 end
  subject { 1 }
  subject do 1 end
  subject { 1 }
  subject &blk
  subject(&blk)
  subject foo do 1 end
  subject! do 1 end
  subject { 1 }
  subject
  subject
  let (:subject) { 1 }
end
