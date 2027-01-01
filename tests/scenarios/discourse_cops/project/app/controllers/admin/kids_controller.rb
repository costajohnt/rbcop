class Admin::KidsController < Admin::BaseController
end
class A < GoodController; end
class B < BadController; end
class C < BrokenController; end
class D < EmptyController; end
class E < TwoController; end
class F < DisabledController; end
class G < ChainController; end
class H < BaseController; end
class I < ::Admin::BaseController; end
class J; requires_plugin X; end
class K; requires_plugin X; foo; end
class L; requires_plugin; end
class M; requires_plugin X, Y; end
class N; x.requires_plugin X; end
class O; (requires_plugin X); end
class P; requires_plugin(X) { 1 }; end
class Q < Struct.new(:a); end
class R < x::GoodController; end
class S; class T < GoodController; end; end
class U; begin; requires_plugin X; end; end
class V; requires_plugin X; rescue; end
class W; requires_plugin(&x); end
module X; end
class Y < MentionController; end
class Z < CasedController; end
