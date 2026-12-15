def foo(a)
  [a: foo]
  [a:]
  [1, b: a]
  [b: [a]]
  [b: { c: a }]
  [**a]
  [1, b: 2]
  [b: 2]
  [1, b: { c: 1 }]
  [b: [1], c: :d]
  [**a, b: 1]
  nil
end
