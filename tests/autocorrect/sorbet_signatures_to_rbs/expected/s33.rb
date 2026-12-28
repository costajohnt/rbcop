# typed: true
class A
  self.sig { void } # e
  #: (*untyped, **nil) -> untyped
  def self.foo(*r, **nil)
    1
  end
end
