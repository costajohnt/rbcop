# typed: true
sig { checked(:never).params(r: T.self_type).void } # e
def self.foo(*r)
  1
end
