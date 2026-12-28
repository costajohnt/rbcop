# typed: true
sig { bind(Foo).params(x: T.anything).returns(T.nilable(T.proc.bind(Foo).returns(Integer))) } # e
attr_writer :x
