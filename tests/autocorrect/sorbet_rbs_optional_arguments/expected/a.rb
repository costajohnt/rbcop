class A
  sig { params(a: ::T.nilable(String)).void }
  def a(a = nil); end

  sig { params(a: Integer).void }
  def b(a = 1); end

  sig { params(a: Integer).void }
  def c(a = 1); end

  sig { params(a: Integer, b: String).void }
  def d(a = 1, b = ""); end

  sig { params(a: Integer, b: ::T.nilable(String)).void }
  def e(a: 1, b: nil); end

  sig { params(a: Integer, b: String, c: ::T.untyped).returns(Integer) }
  def f(a = 1, b: "", **c); end

  sig { params(a: Integer, b: Integer, block: ::T.nilable(::T.proc.params(x: Integer).void)).void }
  def g(a, b = 1, &block); end

  sig { params(a: ::T.proc.params(arg0: Integer).returns(String)).void }
  def h(a = nil); end

  sig { params(name: ::T.any(String, Symbol), b: ::T::Array[Integer]).returns(::T::Boolean) }
  def i(name = :a, b = []); end

  sig { returns(::T.any(Bundler::StubSpecification, ::Gem::Specification)) }
  def j
    1
  end

  sig { params(a: String, b: Integer).void }
  def k(a = "", b: 1); end

  sig { params(a: String, b: Integer).void }
  def l(a = "", b); end

  sig { type_parameters(:T).params(a: ::T.type_parameter(:T)).returns(::T.type_parameter(:T)) }
  def m(a = nil); end
end

class B
  sig { params(a: ::String, b: ::T::Array[::Integer]).returns(::T) }
  def a(a, b); end

  sig { params(a: ::T.proc.params(arg0: ::Integer).returns(::String), b: ::T.nilable(::Foo::Bar)).void }
  def b(a, b = nil); end

  sig { returns(::T.nilable(::String)) }
  attr_reader :c
end
