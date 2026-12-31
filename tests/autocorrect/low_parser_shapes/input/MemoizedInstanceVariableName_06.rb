def foo
  bar
rescue
  1
else
  @baz ||= 1
ensure
  3
end
