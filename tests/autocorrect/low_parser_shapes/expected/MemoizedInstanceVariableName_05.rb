def foo
  bar
rescue
  1
else
  2
ensure
  @foo ||= 1
end
