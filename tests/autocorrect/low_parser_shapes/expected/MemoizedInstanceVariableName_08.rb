define_method(:foo) do
  bar
ensure
  @foo ||= 1
end
