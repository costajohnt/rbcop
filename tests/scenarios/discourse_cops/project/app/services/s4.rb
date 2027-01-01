class S
include Service::Base
rescue
1
end
class T
  attribute :a, default: {}
  step :a

  step :b
  params do
    1
  end
end
