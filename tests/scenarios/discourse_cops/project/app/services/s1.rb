class S
include Service::Base, X
end
class T
  attribute :a, default: {}
  step :a

  step :b
  params do
    1
  end
end
