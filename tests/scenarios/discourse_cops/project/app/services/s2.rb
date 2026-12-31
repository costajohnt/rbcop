class S
extend Service::Base
end
class T
  attribute :a, default: {}
  step :a

  step :b
  params do
    1
  end
end
