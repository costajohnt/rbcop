context('a') { (it { a }; it { b }) }
context('b') { it { a }; it { b } }
