a = _("Foo bar baz.")
a = _('Foo bar baz.')
a = _(%q(Foo bar baz.))
a = _(%Q(Foo bar baz.))
a = _(%(Foo bar baz!))
a = _("Foo bar baz?\n")
a = _("foo.\nFoo bar baz.\nzip")
a = _("Foo\tbar.")
a = _("Foo\u00a0bar.")
a = _("Éa bar.")
a = _("Ⅷ bar.")
a = "ǅ bar."
a = "Foo  \r\n"
a = _("Foo bar.\r")
a = _("Foo bar.\n\n")
a = ""
a = %()
a = ?F
a = "Foo bar." "baz"
a = "baz" "Foo bar."
a = "baz" 'Foo bar.' "#{x} Zip zap."
a = "Foo #{x} bar."
a = "#{x} Foo bar."
a = "Foo bar. #{x}"
a = "#{x}Foo bar."
a = "a #{_("Foo bar.")} b"
a = "a #{(_("Foo bar."))} b"
a = "a #{_("Foo bar."); 1} b"
a = "a #{1; _("Foo bar.")} b"
a = "a #{_("Foo bar.").freeze} b"
a = "a #{"q #{1} Foo bar."} b"
a = "a #{"Foo bar. #{1}"} b"
a = "#@x Foo bar."
a = `_(Foo bar.)`
a = `Foo bar. #{x}`
a = `ls #{x}_( Foo bar.)`
a = %x(_(Foo bar.
)_(Zip zap.
)zap)
a = :"Foo bar."
a = :"Foo bar. #{x}"
a = :"_(Foo bar.
)_(Zip zap.)"
a = { "Foo bar.": 1 }
a = { "Foo bar. #{x}": 1 }
a = { _("Foo bar.") => 1 }
a = { b: _("Foo bar.") }
a = /Foo bar./
a = /Foo bar. #{x}/
a = /Foo bar. #{_("Foo bar.")}/
a = /Foo bar./ =~ _("Foo bar.")
if /Foo bar./ then 1 end
a = _("Foo bar.") =~ /Foo/
a = %w[_(Foo\ bar.) b]
a = %W[_(Foo\ bar.) #{x}\ Foo\ bar. b]
a = [_("Foo bar."), "x"]
a = _("Foo bar.") + _("Zip zap.")
a = _("Foo bar.").freeze
a = _("Foo bar.").t
a = "Foo bar."._
a = _("Foo bar.") % 1
a = "\xff Foo bar."
a = "Foo \xE3 bar."
a = "Foo bar.
zip"
a = "zip
Foo bar."
a = "zip
Foo bar.
"
a = 'zip
Foo bar.'
a = _("Foo \
bar.")
a = 'Foo \
bar.'
a = "zip \
Foo bar."
a = _(<<~X)
  Foo bar.
X
a = <<~X
  Foo bar.
  zip
X
a = <<~X
  zip
  Foo bar.
X
a = <<~X
  Foo #{x} bar.
X
a = <<~X
  #{x} Foo bar.
  Zip zap.
X
a = _(<<~X)
  Foo \
  bar.
X
a = <<~X
  Foo \
  bar.
  zip
X
a = <<~'X'
  Foo \
  bar.
X
a = _(<<-X)
  Foo bar.
  X
a = _(<<X).strip
Foo bar.
X
a = <<~X
X
foo.call(_("Foo bar."))
h[_("Foo bar.")]
h&.[]("Foo bar.")
h.[](_("Foo bar."))
h[_("Foo bar.")] = 1
h[1] = _("Foo bar.")
h[_("Foo bar.")] += 1
h[_("Foo bar.")] ||= 1
h[_("Foo bar.")] &&= 1
h[1] += _("Foo bar.")
h[1] ||= _("Foo bar.")
_("Foo bar.")[0]
_("Foo bar.")[0] += 1
h[_("Foo bar.")], b = 1, 2
h["Foo bar. #{x}"]
h[[_("Foo bar.")]]
h[1, _("Foo bar.")]
h { _("Foo bar.") }
h[1] { "Foo bar." }
def [](x); "Foo bar."; end
def [](x) = "Foo bar."
def new; _("Foo bar."); end
Foo.new(_("Foo bar."))
super(_("Foo bar."))
super { _("Foo bar.") }
defined?(_("Foo bar."))
-> { _("Foo bar.") }
->(a = _("Foo bar.")) { }
x ? _("Foo bar.") : _("Zip zap.")
x and _("Foo bar.")
!_("Foo bar.")
not _("Foo bar.")
a += _("Foo bar.")
a.b += _("Foo bar.")
a.b = _("Foo bar.")
case x when _("Foo bar.") then _("Zip zap.") end
begin; _("Foo bar."); end
begin; _("Foo bar."); ensure; _("Zip zap."); end
begin; rescue _("Foo bar."); end
x rescue _("Foo bar.")
_("Foo bar.")
(_("Foo bar."))
_("Foo bar.") ; _("Zip zap.")
[*_("Foo bar.")]
foo(*_("Foo bar."))
foo(**_("Foo bar."))
foo(&_("Foo bar."))
_
