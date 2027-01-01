"Foo bar.".t += 1
"Foo bar."._ += 1
"Foo bar."&._ += 1
t("Foo bar.")
t "Foo bar."
t("Foo bar.", "Zip zap.")
t("a", default: "Foo bar.")
t(("Foo bar."))
t("Foo bar.") { "Foo bar." }
t!("Foo bar.")
translate("Foo bar.")
translate!("Foo bar.")
t = "Foo bar."
foo.t = "Foo bar."
self.t("Foo bar.")
I18n.t("Foo bar.")
I18n&.t("Foo bar.")
I18n::t("Foo bar.")
::I18n.t("Foo bar.")
Foo::I18n.t("Foo bar.")
I18n().t("Foo bar.")
I18n(1).t("Foo bar.")
I18n(&b).t("Foo bar.")
(I18n).t("Foo bar.")
I18n.t("Foo bar. #{x}")
Foo.t("Foo bar.")
foo.t("Foo bar.")
I18n.t("Foo bar." + "Zip zap.")
_("Foo bar.")
_ "Foo bar."
_("Foo bar." % 1)
_(("Foo bar."))
foo._("Foo bar.")
foo&._("Foo bar.")
n_("Foo bar.", "Foo bars.", 1)
foo._ = "Foo bar."
foo.s_ = "Foo bar. #{x} %s"
N_("Foo bar. #{x}")
_("a #{x}")
_("a #{x}".foo)
_(foo, "a #{x}")
_(a: "a #{x}")
_(foo { "a #{x}" })
_(->(a) { "a #{x}" })
_(foo, &->(a) { "a #{x}" })
_('a #{x}')
_("a \#{x}")
_('a #{}')
_("a #{}")
_(%w[a#{x} b])
_(%W[a#{x} b])
_(/a #{x}/)
_(/a \#{x}/)
_(/a #{"b #{c}"}/)
_(`a #{x}`)
_(`a \#{x}`)
_(`a #{"b #{x}"}`)
_(:"a #{x}")
_(:"a \#{x}")
_(:'a #{x}
b')
_(:"a #{"b #{x}"}")
_({ "a #{x}": 1 })
_({ "a #{x}" => 1 })
_("a" "b #{x}")
_("a
#{x}")
_("#@x")
_(<<~X)
  a #{x} %s
X
_(<<~X, "b #{x} %s")
  a
X
_(<<~X.foo("b #{x} %s"))
  a
X
_(<<~'X')
  a #{x} %s
X
_(<<~`X`)
  a \#{x} %s
X
_("a %s")
_("a %d" % 1)
_("a %-5.2f")
_("a %5")
_("a %<b>s")
_("a %{b}")
_("a %.3e")
_("a %-+d")
_("100% a")
_("100%a")
_("a %%s")
_(%q(a))
_(%w[%s])
_(/%s/)
_(`%s`)
_(:"%s")
_(:"%s
a")
_(:"%s #{x}")
_({ "%s" => 1 })
_(foo("%s"))
_(foo { |a = "%s"| a })
_(if x then "%s" end)
_(def foo; "%s"; end)
_(__FILE__)
_(?%)
_()
_(&b)
_("a %s", &b)
_(*"%s")
_(**{ a: "%s" })
_(x, *y, "#{1}")
foo&._("%s #{x}")
np_("a", "b %s", "c", 1)
D_("a %s")
t("a.#{x}")
t "a.#{x}"
t!("a.#{x}")
translate("a.#{x}")
translate!("a.#{x}")
I18n.t("a.#{x}")
I18n&.t("a.#{x}")
foo.t("a.#{x}")
foo.t = "a.#{x}"
foo.translate = "a.#{x}"
t(".a", b: "#{x}")
t(".a", b: { c: "#{x}" })
t(x, "#{y}")
t(:"a.#{x}")
t("a." + "#{x}")
t(foo.bar("#{x}")) { }
t("a") { "#{x}" }
t(<<~X)
  #{x}
X
t([1, "#{x}"], 2)
t(-> { "#{x}" })
t(foo do "#{x}" end)
t(a ? "#{x}" : 1)
