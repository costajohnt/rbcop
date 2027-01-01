# typed: true
# @overridable
sig { overridable.params(void: NilClass).void }
def foo(a, *r, &blk); end
