# typed: true
# @param x
# @override(allow_incompatible: true)
#: ({  }?, ?{ 'b c' => (T & untyped) }? `q`, **{ ?'\'\\ \n' => T } `q`) -> :a?
def foo(a, b, o = 1, l: 1); end
