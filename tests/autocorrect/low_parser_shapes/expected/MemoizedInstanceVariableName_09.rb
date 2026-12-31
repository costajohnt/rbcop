def foo
  @baz ||= 1
rescue
  3
end
