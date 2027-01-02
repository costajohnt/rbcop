# typed: true
class A
  self.sig { override(allow_incompatible: true).params(r: T.noreturn, blk: T.nilable(String)).returns(T::Array[Integer]) } # e
  #: (*untyped) ?{ (?) -> untyped } -> untyped
  def foo(*r, &blk)
    1
  end
end
