# typed: true
# @final
# @abstract
sig(:final) { abstract.params(x: Symbol).returns(Symbol) }
attr_writer :x
