RSpec.describe Foo do
  it 'a' do
    expect { foo }.to change(Foo, :bar).by(0)
    expect { foo }.to change { Foo.bar }.by(0)
    expect { foo }.to change(Foo, :bar)
      .by(0)
    expect { foo }.to change(Foo, :bar).  by(0)
    expect { foo }.to change(Foo, :bar).by(0).and change(Foo, :baz).by(0)
    expect { foo }.to change(Foo, :bar).by(0) & change(Foo, :baz).by(0)
    expect { foo }.to change(Foo, :bar).by(0) | change { Foo.baz }.by(0)
    expect { foo }.to change(Foo, :bar).by(0).or change(Foo, :baz).by(1)
    expect { foo }
      .to change(Foo, :bar).by(0)
      .and change(Foo, :baz)
      .by(0)
    expect { foo }.to change(Foo, :bar).by(0) & change(Foo, :baz).by(0); other_code
    expect { foo }.to change { Foo.bar }
      .by(0) & change(Foo, :baz).by(1); more(code)
    expect { foo }.to a_block_changing(Foo, :bar).by(0).and changing(Foo, :baz).by(0)
    expect { foo }.to change(Foo, :bar).by 0
    expect { foo }.to(change(Foo, :bar).by(0) & change(Foo, :baz).by(0) & change(Foo, :qux).by(0))
    expect { foo }.to change(Foo, :bar) # why
      .by(0)
  end
end
