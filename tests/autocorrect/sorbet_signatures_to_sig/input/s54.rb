# typed: true
# @final
# @param x
#: (((Enumerator::Lazy | ::Array) & (Foo::my_alias | Integer) & :a)? e, ?(^() -> void & untyped & Foo | Ea), Ea) -> void
def method_added(a, o = 1); end
