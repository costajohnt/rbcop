# typed: true
# @override(allow_incompatible: true)
# @param x
sig { override(allow_incompatible: true).returns(::T.all(Array, Integer)) }
attr_reader :x
