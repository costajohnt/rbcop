# typed: true
sig { abstract.overridable.params(blk: [Integer, String]).void } # e
def foo(&blk)
  1
end
