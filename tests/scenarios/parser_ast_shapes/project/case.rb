case x
  when 1; foo; end
case x
  when 1 then foo; end
case x
  when 1; foo end
case x
  in 1; foo end
case x
  in a if b; foo end
case x
  when 1 ; end
case x
  when 1, 2
  ; foo end
case x
  when 1
    foo end
case x
  when 1; foo
  else; bar end
case x
  when 1; foo
  when 2 # c
    bar
end
