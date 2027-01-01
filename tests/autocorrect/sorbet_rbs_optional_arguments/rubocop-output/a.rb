class A
  #: (?String? a) -> void
  def a(a = nil); end

  #: (?Integer a) -> void
  def b(a = 1); end

  #: (?Integer) -> void
  def c(a = 1); end

  #: (? Integer a, ?String b) -> void
  def d(a = 1, b = ""); end

  #: (?a: Integer, ?b: String?) -> void
  def e(a: 1, b: nil); end

  #: (?Integer a, ?b: String, **untyped c) -> Integer
  def f(a = 1, b: "", **c); end

  #: (Integer a, ?Integer b) ?{ (?Integer x) -> void } -> void
  def g(a, b = 1, &block); end

  #: (?^(?Integer) -> String a) -> void
  def h(a = nil); end

  #: (?(String | Symbol) name, ?Array[Integer] b) -> bool
  def i(name = :a, b = []); end

  #: -> (Bundler::StubSpecification | ::Gem::Specification)
  def j
    1
  end

  #: (
  #|   ?String a,
  #|   ?b: Integer
  #| ) -> void
  def k(a = "", b: 1); end

  #: (?String a, Integer b) -> void
  def l(a = "", b); end

  #: [T] (?T a) -> T
  def m(a = nil); end
end

class B
  #: (::String a, ::Array[::Integer] b) -> ::T
  def a(a, b); end

  #: (^(::Integer) -> ::String a, ?::Foo::Bar? b) -> void
  def b(a, b = nil); end

  #: ::String?
  attr_reader :c
end
