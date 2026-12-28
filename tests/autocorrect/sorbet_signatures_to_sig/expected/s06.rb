# typed: true
# @overridable
# @override(allow_incompatible: :visibility)
sig { override(allow_incompatible: :visibility).overridable.returns(Boolish) }
# @final
attr_reader :x
