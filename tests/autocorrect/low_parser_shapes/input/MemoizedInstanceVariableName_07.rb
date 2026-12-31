def foo
  @baz ||= 1
ensure
  3
end
