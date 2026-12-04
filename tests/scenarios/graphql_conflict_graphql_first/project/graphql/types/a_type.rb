class AType < BaseObject
  field :pi, String, description: "x"

  def pi
    object.pretty_inspect
  end
end
class BType < BaseObject
  field :pp_key, String, description: "x"

  def pp_key
    object[:pretty_print]
  end
end
