A = %w(a  b).freeze
B = %w( a b ).freeze

class Foo
  def call = used

  private

  def used = 1

  def unused = 2
end
