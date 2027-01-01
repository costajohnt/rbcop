# typed: true
sig { params(x: [::T.noreturn]).returns([::T.noreturn]) }
sig { params(x: ::T.nilable(MyAlias)).returns(::T.nilable(MyAlias)) }
attr_writer :x
