def foo
  bar
rescue
  1
else
  @foo ||= 1
end
