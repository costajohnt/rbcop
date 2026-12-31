expect(user.created_at).to eq(Time.zone.now)
expect(created_at).not_to eq(x)
expect(user.created_at).to_not eq(x)
expect(user.created_at).to eq(nil)
expect(user.created_at).to eq(x, y)
expect(user.created_at).to eq x
expect(user&.created_at).to eq(x)
expect(user.created_at(1)).to eq(x)
expect(user.created_at { 1 }).to eq(x)
expect(user.created).to eq(x)
expect(user.created_at).to be(x)
expect(user.created_at).to eq(&x)
expect(user.created_at).to eq(x) { 1 }
expect(user.created_at).to(eq(x), "msg")
expect { user.created_at }.to eq(x)
expect(user.created_at)&.to eq(x)
created_at = 1
expect(created_at).to eq(x)
expect(_at).to eq(x)
