def raise; _("Foo bar."); end
def raise(a = _("Foo bar.")); end
def fail = _("Foo bar.")
def self.fail = _("Foo bar.")
def fail; _("Foo bar."); 1; end
def fail; _("Foo bar."); rescue; _("Zip zap."); end
raise _(_("Foo bar."))
raise(_(_("Foo bar.")))
raise Foo, _(_("Foo bar."))
raise Foo.new(_("Foo bar."))
raise Foo.new(Bar.new(_("Foo bar.")))
raise Foo.new(_("Foo bar.")).tap { }
raise Foo.new(_("Foo bar.")) { 1 }
raise Foo.new { _("Foo bar.") }
raise { _("Foo bar.") }
raise(Foo.new(_("Foo bar.")).foo)
raise Foo, "Foo bar. #{x}"
raise "Foo bar." "Zip zap."
raise _(_("Foo bar.")) if x
raise (_("Foo bar."))
raise Foo.new(a: _("Foo bar."))
raise Foo::Bar.new(1, _("Foo bar.")), _("Zip zap.")
foo.raise _(_("Foo bar."))
foo&.raise _("Foo bar.")
foo&.fail Foo&.new(_("Foo bar."))
foo.raise = _(_("Foo bar."))
foo.fail = _("x")
foo.fail = x
raise str
raise strip
raise foo.strip
raise foo.string
raise foo.dstr
raise foo.xstr
raise foo.bar
raise :str
raise :string
raise @str
raise $str
raise String
raise String, foo
raise Str.new(foo)
raise foo(str: 1)
raise foo(string: 1), 2
raise _("a")
raise _('a')
raise _(%q(a))
raise "a" + "b"
raise "a" + b
raise a + "b"
raise a.+("b")
raise a + b
raise -"a"
raise +"a"
raise "a".foo + 1
raise "a" "b"
raise "a" \
  "b"
raise "a
b"
raise _("a
")
raise "a #{x}"
raise "a #{x}
 b"
raise _("a \
b")
raise _(<<~X)
  a
X
raise <<~X
  a
  b
X
raise _(<<~X)
  a \
  b
X
raise <<~X
  a #{x}
X
raise(<<~X.foo)
  a
  b
X
raise Foo
raise Foo, a
raise Foo, _("a")
raise Foo, "a #{x}"
raise Foo, _("a"), caller
raise Foo, a: 1
raise Foo, a, "b"
raise Foo, a + b
raise Foo, a.b(+ 1)
raise Foo, + 1
raise Foo, a, + b
raise Foo, +a
raise Foo, a.b(c +
  d)
raise Foo, foo {
  1
}
raise Foo, (foo do
  1 end)
raise Foo, foo(1,
  2) { 1 }
raise Foo, ->(a) {
  1 }
raise Foo, <<~X
  a #{b} %s
X
raise Foo, /a#{b}/
raise Foo, /a
b/x
raise Foo, :"a
b"
raise Foo, :"a #{b}"
raise Foo, `a
b`
raise Foo, `a #{"b #{c}"}`
raise Foo, _(__FILE__)
raise _(__FILE__)
raise Foo, _(?a)
raise Foo, nil
raise Foo, &b
raise _("a"), &b
raise &b
raise *a
raise *"a"
raise Foo, *a
raise(*%w[a b])
raise ::Foo, _("a")
raise Foo::Bar, _("a")
raise foo::Bar, _("a")
raise Foo.new("a")
raise Foo.new("a"), "b"
raise Foo.new("a #{b}")
raise Foo.new("a" + b)
raise Foo.new(
  "a"
)
raise Foo.new(foo)
raise Foo.new(str)
raise foo, "a"
raise _("a"), foo
raise _("a"), cause: x
raise _("a") unless b
raise ["a"]
raise({ "a" => 1 })
raise("a" => 1)
raise(a: "b")
raise ("a")
raise ("a"), 1
raise a ? "b" : "c"
raise a || "b"
raise [a, "b"].join("+")
raise _("a")
raise Foo, _("a")
raise Foo, _("a") + "b"
raise Foo, "a #{_}"
raise Foo, "a #{_("b")}"
raise Foo, foo._
raise Foo, a._ += 1
raise Foo, (a.b += 1)
raise Foo, (a.s_ ||= "b")
raise Foo.n_("a")
_.raise "a"
_("b").raise "a"
_("b").foo.raise "a"
foo.raise _("a")
foo&.raise "a"
self.raise _("a")
Kernel.raise _("a")
Kernel::fail _("a")
raise(_("a")) { _("b") }
raise(_("a")) { "b" }
raise(foo { "b" })
raise(foo { _("b") })
raise(def str; end)
raise(begin; "a"; end)
raise
raise()
fail _("a")
fail
fail Foo, _("a")
fail "a" "b #{c}" + d
raise "日本 #{x}", 1
raise Foo, _("日本")
raise Foo, "a".then { |str| str }
raise Foo, _("a\nb")
raise foo[:str]
raise foo["a"]
raise foo.str = 1
raise (str = 1)
raise a.b&.str
raise super("a")
raise defined?(str)
raise %w[a b].join
raise "%s" % a
raise "a" % [b, c +
  d]
raise 1, 2
raise "a".."b"
raise "a" =~ /b/
raise /a/ =~ "b"
raise /a/ =~ b
raise /a/
raise "a" => e
raise Foo, 'multi ' \
  'line'
