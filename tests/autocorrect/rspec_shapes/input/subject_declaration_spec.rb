RSpec.describe Foo do
  let(:subject) { 1 }
  let :subject do 1 end
  let! :subject do 1 end
  subject(:subject) { 1 }
  subject :subject do 1 end
  let('subject') { 1 }
  let :subject, &blk
  let(:subject, &blk)
  let :subject, foo do 1 end
  subject! 'subject' do 1 end
  let(:subject!) { 1 }
  let :subject
  let(:subject)
  let (:subject) { 1 }
end
