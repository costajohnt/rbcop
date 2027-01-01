x = -> do # note
  def a = 1
end
y = ->(z) { # note
  def b = 1
}
def self.c
  super do # note
    def d = 1
  end
  super(1) do # note
    def e = 1
  end
  yield # note
  def f = 1
end
Class.new do # note
  class Foo
    def g = 1
  end
end
foo do # note
  module Bar
    def h = 1
  end
end
class Baz # note
  def i = 1
end
if x # note
  def j = 1
end
begin # note
  def k = 1
end
foo do # note
  private def l = 1
  module_function def m = 1
end
foo do # note
  module_function def n = 1
end
while x do # note
  def o = 1
end
class << self # note
  def p = 1
end
foo&.bar do # note
  def q = 1
end
foo[1] do # note
  def r = 1
end
foo do # :nodoc: all
  class Hidden
    def s = 1
  end
end
foo do # :nodoc:
  class Shown
    def t = 1
  end
end
bar(1) { # note
  # Documented.
  class Qux
    def u = 1
  end
}
