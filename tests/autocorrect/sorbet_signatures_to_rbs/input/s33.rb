# typed: true
class A
  self.sig { void } # e
  def self.foo(*r, **nil)
    1
  end
end
