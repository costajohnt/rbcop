define_method(:foo) do
  bar
ensure
  @baz ||= 1
end
