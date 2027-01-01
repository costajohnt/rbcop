# typed: true
self.sig { bind(Foo).checked(:never).params(x: T.untyped).void }
#: untyped
attr_accessor :x
