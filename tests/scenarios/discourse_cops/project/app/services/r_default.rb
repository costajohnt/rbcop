class Before
  attribute :a, default: {}
end
class S
  include(Service::Base)
  attribute :a, default: {}
  attribute :b, default: []
  attribute :c, :array, default: []
  attribute :d, :integer, default: [1, 2]
  attribute :e, default: %w[a b]
  attribute :f, default: { a: 1,
    b: 2 }
  attribute :g, default: -> { {} }
  attribute :h, "default" => {}
  attribute :i, { default: {} }
  attribute default: {}
  attribute :j, x: 1, **y, default: []
  attribute(:k, default: {}) { 1 }
  x.attribute :l, default: {}
  attribute :m, default: [], default: {}
  attribute :n, default: 1, default: {}
  attribute :o, default: {}, &x
  attribute *z, default: {}
  attribute :p, default: {}.freeze
  attribute :q, default: ([])
  attribute :r, default: [<<~X]
    a
  X
end
