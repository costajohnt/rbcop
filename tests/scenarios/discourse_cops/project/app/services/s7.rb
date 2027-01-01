class S
include(Service::Base) { 1 }
end
class T
  attribute :a, default: {}
  step :a

  step :b
  params do
    1
  end
end
