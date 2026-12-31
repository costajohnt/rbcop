def foo
  bar
ensure
  @baz ||= 1
end
