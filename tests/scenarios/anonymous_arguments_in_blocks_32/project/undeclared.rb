def m
  rows.each { emit(*) }
  ->(x) { emit([*], { ** }) }
  not(a)
end
