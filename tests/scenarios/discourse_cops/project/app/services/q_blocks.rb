class S
  include Service::Base
  model :a
  params do
    attribute :b
    options do
      attribute :c
    end
    attribute :d
  end
  policy :e
  transaction do
    step :f
    step :g
  end
  step :h

  try do
    step :i
  end
  try do
    step :i
  end
  try do
    step :j
  end
  # comment
  foo(1) do
    2
  end
  bar {
    1
  }
  only_if(:x) do
    step :y
  end
  a.b do
    1
  end
  -> do
    1
  end
  -> (x) {
    2
  }
  step :k
  step :l; params do
    3
  end
  step :m
  numb do
    _1
  end
  super do
    1
  end
  x = params do
    1
  end
  only do
    params do
      1
    end
  end
  begin
    step :n
    params do
      1
    end
    step :o
  end
  begin
    step :n
    params do
      2
    end
    step :o
  rescue
    step :p
    params do
      3
    end
  end
  é = 1; params do
    ü
  end
end
params do
  1
end
foo
