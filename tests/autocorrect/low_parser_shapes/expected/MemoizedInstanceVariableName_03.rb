def foo
  begin
    bar
  ensure
    @baz ||= 1
  end
end
