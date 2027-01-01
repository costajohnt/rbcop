raise "Foo bar."
raise Foo, "Foo bar. #{x}"
raise Foo.new(Bar.new("a b"))
raise Foo.new { "a b" }
foo&.fail Foo.new("a b")
raise Foo.new("a b").foo
raise foo: "a b"
def fail = "a b"
puts "Foo bar.", "a b", "a b.", "Foo bar", "A 𖺠 b.", "Foo　b"
t("a b")
h["a b"]
