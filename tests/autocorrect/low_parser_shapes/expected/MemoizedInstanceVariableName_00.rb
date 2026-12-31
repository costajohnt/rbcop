def foo
  bar
ensure
  @foo ||= 1
end
