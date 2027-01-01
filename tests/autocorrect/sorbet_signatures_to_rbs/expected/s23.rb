# typed: true
self.sig { params(blk: T::Array[Integer]).void } # e
#: ?{ (?) -> untyped } -> untyped
def self.foo(&blk); end
