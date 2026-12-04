class AType < BaseObject
  field :avg_price_total, Float
  field :avg_price_count, Float
  field :avg_cost_total, Float
  field :min_price, Float
  field :is_active, Boolean
  field :has_x_y, Boolean
  field :foo_bar_baz_qux, String
  field :foo_bar_baz_quux, String
  field :foo_foo_bar_baz, String
  field :userName, String
  field :userEmail, String
  field :user_id, ID
  field :HTMLBody, String
  field :HTMLTitle, String
  field :x_y do
    description "a"
  end
  field :x_z, String
end
