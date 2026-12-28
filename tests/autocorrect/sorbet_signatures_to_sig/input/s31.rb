# typed: true
# @without_runtime
# @param x
#: (?Hash | Hash | Foo | "#{x}" | ^(_Each, ?-1 b, Hash, foo?: Hash,
#| foo?: T) -> :"a b", *U) -> void
#: [t, t] (singleton(_Each), ?end: {  }?, b: "#{x}"?) -> Integer
def foo(a, l: 1, &blk); end
