# typed: true
# @override(allow_incompatible: true)
# @override
#: (Integer Foo, *^(Integer `q`, ?1_000, **boolish) -> { ?1 => Integer, ?type: T::Array, ?e: String }) -> void
def self.foo(a, b, o = 1); end
