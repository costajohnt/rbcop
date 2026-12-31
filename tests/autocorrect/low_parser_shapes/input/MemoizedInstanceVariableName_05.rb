def foo
  bar
rescue
  1
else
  2
ensure
  @baz ||= 1
end
