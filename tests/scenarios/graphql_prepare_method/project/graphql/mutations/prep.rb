class M < BaseMutation
  argument :a, String, prepare: ->(v, ctx) { v.strip }
  argument :b, String, prepare: :strip_it
  argument :c, String, prepare: "strip_it"
  argument :d, String, prepare: PREPARE
  public_argument :e, String, prepare: lambda { |v, ctx| v }
  argument :f, String, prepare: -> { _1 }
  argument :g, String, prepare: 'single'
  argument :h, String, prepare: ->(v) { v }, required: true
  self.argument :i, String, prepare: -> (v) { v }
end
