# typed: true
self.sig { bind(Foo).checked(:never).params(x: T.untyped).void }
attr_accessor :x
