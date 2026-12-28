# typed: true
sig { type_parameters(:U).params(a: T.type_parameter(:U), b: Integer, r: T.any(Integer, String)).returns(String) }
T::Sig::WithoutRuntime.sig { params(a: T.type_parameter(:U), b: T.any(Integer, String), r: T::Enumerable[E]).void }
def self.foo(a, b, *r); end
