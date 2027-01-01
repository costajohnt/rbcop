# typed: true
class A
  sig do
    void
      .override
      .params(kr: Foo::Bar)
  end
  def self.foo(**kr); end
end
