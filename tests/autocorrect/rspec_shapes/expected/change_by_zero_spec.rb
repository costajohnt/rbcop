RSpec.describe Foo do
  it 'a' do
    expect { foo }.not_to change(Foo, :bar)
    expect { foo }.not_to change { Foo.bar }
    expect { foo }.not_to change(Foo, :bar)
    expect { foo }.not_to change(Foo, :bar)
    expect { foo }.to not_change(Foo, :bar).and not_change(Foo, :baz)
    expect { foo }.to not_change(Foo, :bar) & not_change(Foo, :baz)
    expect { foo }.to not_change(Foo, :bar) | not_change { Foo.baz }
    expect { foo }.to not_change(Foo, :bar).or change(Foo, :baz).by(1)
    expect { foo }
      .to not_change(Foo, :bar)
      .and not_change(Foo, :baz)
    expect { foo }.to not_change(Foo, :bar) & not_change(Foo, :baz); other_code
    expect { foo }.to not_change { Foo.bar } & change(Foo, :baz).by(1); more(code)
    expect { foo }.to not_change(Foo, :bar).and not_change(Foo, :baz)
    expect { foo }.not_to change(Foo, :bar)
    expect { foo }.to(not_change(Foo, :bar) & not_change(Foo, :baz) & not_change(Foo, :qux))
    expect { foo }.not_to change(Foo, :bar)
  end
end
