# typed: true
# @overridable
# @param x
#: { if: U["a", ^(?false, untyped,) -> void], if: ^(e: Foo::Bar `q`) -> void, void:[] }?
# @final
attr_reader :x
