if a.save then a.save end
if (a.save)
  b
else
  a.save
end
a.save ? a.save : 1
case a.save
when 1 then a.save
end
if a.save then b.save end
if a.create then a.create end
foo([a.create { |x| x }])
foo([a.create])
foo(b: a.create { |x| x })
