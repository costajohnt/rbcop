a = "Foo bar baz."
a = 'Foo bar baz.'
a = %q(Foo bar baz.)
a = %Q(Foo bar baz.)
a = %(Foo bar baz!)
a = "Foo bar baz?\n"
a = "foo.\nFoo bar baz.\nzip"
a = "Foo\tbar."
a = "Foo\u00a0bar."
a = "Éa bar."
a = "Ⅷ bar."
a = "ǅ bar."
a = "Foo  \r\n"
a = "Foo bar.\r"
a = "Foo bar.\n\n"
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
a = "a #{"Foo bar."} b"
a = "a #{("Foo bar.")} b"
a = "a #{"Foo bar."; 1} b"
a = "a #{1; "Foo bar."} b"
a = "a #{"Foo bar.".freeze} b"
a = "a #{"q #{1} Foo bar."} b"
a = "a #{"Foo bar. #{1}"} b"
a = "#@x Foo bar."
a = `Foo bar.`
a = `Foo bar. #{x}`
a = `ls #{x} Foo bar.`
a = %x(Foo bar.
Zip zap.
zap)
a = :"Foo bar."
a = :"Foo bar. #{x}"
a = :"Foo bar.
Zip zap."
a = { "Foo bar.": 1 }
a = { "Foo bar. #{x}": 1 }
a = { "Foo bar." => 1 }
a = { b: "Foo bar." }
a = /Foo bar./
a = /Foo bar. #{x}/
a = /Foo bar. #{"Foo bar."}/
a = /Foo bar./ =~ "Foo bar."
if /Foo bar./ then 1 end
a = "Foo bar." =~ /Foo/
a = %w[Foo\ bar. b]
a = %W[Foo\ bar. #{x}\ Foo\ bar. b]
a = ["Foo bar.", "x"]
a = "Foo bar." + "Zip zap."
a = "Foo bar.".freeze
a = "Foo bar.".t
a = "Foo bar."._
a = "Foo bar." % 1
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
a = "Foo \
bar."
a = 'Foo \
bar.'
a = "zip \
Foo bar."
a = <<~X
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
a = <<~X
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
a = <<-X
  Foo bar.
  X
a = <<X.strip
Foo bar.
X
a = <<~X
X
a = <<~`X`
  Foo bar.
  zip
X
a = <<~`X`
  Foo #{x} bar.
  Zip zap.
X
a = <<~`X`
  Foo \
  bar.
X
foo.call("Foo bar.")
h["Foo bar."]
h&.[]("Foo bar.")
h.[]("Foo bar.")
h["Foo bar."] = 1
h[1] = "Foo bar."
h["Foo bar."] += 1
h["Foo bar."] ||= 1
h["Foo bar."] &&= 1
h[1] += "Foo bar."
h[1] ||= "Foo bar."
"Foo bar."[0]
"Foo bar."[0] += 1
h["Foo bar."], b = 1, 2
h["Foo bar. #{x}"]
h[["Foo bar."]]
h[1, "Foo bar."]
h { "Foo bar." }
h[1] { "Foo bar." }
def [](x); "Foo bar."; end
def [](x) = "Foo bar."
def new; "Foo bar."; end
Foo.new("Foo bar.")
super("Foo bar.")
super { "Foo bar." }
defined?("Foo bar.")
-> { "Foo bar." }
->(a = "Foo bar.") { }
x ? "Foo bar." : "Zip zap."
x and "Foo bar."
!"Foo bar."
not "Foo bar."
a += "Foo bar."
a.b += "Foo bar."
a.b = "Foo bar."
case x when "Foo bar." then "Zip zap." end
begin; "Foo bar."; end
begin; "Foo bar."; ensure; "Zip zap."; end
begin; rescue "Foo bar."; end
x rescue "Foo bar."
"Foo bar."
("Foo bar.")
"Foo bar." ; "Zip zap."
[*"Foo bar."]
foo(*"Foo bar.")
foo(**"Foo bar.")
foo(&"Foo bar.")
_
