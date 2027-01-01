class S
begin; include Service::Base; end
end
class T
  attribute :a, default: {}
  step :a

  step :b
  params do
    1
  end
end
