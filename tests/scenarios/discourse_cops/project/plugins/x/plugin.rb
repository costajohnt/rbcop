DiscourseEvent.on(:a) { 1 }
DiscourseEvent.on(:a, 1) { 1 }
DiscourseEvent.on(&b)
DiscourseEvent.on
::DiscourseEvent.on(:a)
DiscourseEvent&.on(:a)
load "a"
load File.expand_path("../a.rb", __FILE__)
load("a", true)
load
X.load "a"
load(*a)
A = 1
B, C = 1, 2
D ||= 1
E::F = 1
E::G ||= 3
H &&= 1
I += 1
E::J += 1
E::K &&= 1
E::L, m = 1
::N = 1
A = B1 = 2
for O in x do end
begin; rescue => P; end
class Foo
  Q = 1
  class << self
    R = 1
  end
end
module Bar
  S = 1
  def t; end
end
class << self
  T = 1
  def u; end
end
Class.new do
  U = 1
  def v; end
end
def a; end
def self.b; end
def (x).c; end
def d = 1
def e
  def f; end
end if false
private def g; end
class ::Topic
  X1 = 1
end
class ::TopicSerializer < ::X; end
class Topic; end
class ::A::B; end
class ::A::BSerializer; end
module ::Z; end
class ::Serializers; end
Topic.class_eval { 1 }
TopicSerializer.class_eval do
end
::TopicSerializer.class_eval("x")
A::TopicSerializer.class_eval
topicSerializer.class_eval
class_eval { 1 }
Topic&.class_eval { 1 }
Topic.class_eval ||= 1
