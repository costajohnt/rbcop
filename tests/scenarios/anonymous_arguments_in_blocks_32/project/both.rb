def each_pair(*, **, &)
  rows.each { |*, **| emit(*, **) }
  rows.each { |&| emit(&) }
  rows.each { |*| a { |x| emit(*) } }
  not(a)
end
