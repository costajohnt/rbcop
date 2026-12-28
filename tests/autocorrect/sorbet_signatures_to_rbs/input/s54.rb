# typed: true
sig { on_failure(:raise).returns(T.class_of(Foo)[Bar]) }
sig(:final) { override(allow_incompatible: :visibility).returns(T.noreturn) } # e
attr_accessor :x
