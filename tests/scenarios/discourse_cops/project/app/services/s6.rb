class S
self.include Service::Base
end
class T
  attribute :a, default: {}
  step :a

  step :b
  params do
    1
  end
end
