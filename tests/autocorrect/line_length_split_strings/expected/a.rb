# frozen_string_literal: true

def words
  x = "aaaaaaaaaaaaaaaa bbbbbbbbbbbbbbbbbbbbbbb " \
"ccccccccccccccccccccc ddddddddddddddd " \
"eeeeeeeeeeeeeeeeee fffffffff"
  foo('aaaaaaaaaaaaaaaabbbbbbbbbbbbbbbbbbbbbbbbbbbbcccccc' \
'ccccccccccccccccccccccccccccdddddddddddddddddddddddddeee' \
'eee')
  y = "aaaaaaaaaaaaaaaa #{bbbbbbbbbbbbbbbbbbbbbbb} " \
"ccccccccccccccccccccc dddddd #{eeeeeeeeeeeeeeeeee} ffff " \
"ggggggg"
  z = "#{bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb} cccccc ddddddd"
  [x, y, z]
end

def not_split
  a = { key: 'aaaaaaaaaaaaaaaa bbbbbbbbbbbbbbbbbbbbbbb ccccccccccccccccccccc' }
  b = ['aaaaaaaaaaaaaaaa bbbbbbbbbbbbbbbbbbbbbbb ccccccccccccccccccccc ddd']
  c = %q(aaaaaaaaaaaaaaaa bbbbbbbbbbbbbbbbbbbbbbb ccccccccccccccccccccc ddd)
  d = foo(<<~TEXT, 'aaaaaaaaaaaaaaaa bbbbbbbbbbbbbbbbbbbbbbb cccccccccccccc')
    text
  TEXT
  [a, b, c, d]
end

def escapes
  a = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa" \
"\u{61 62 63 64}bbbbbbbbbbbbb"
  b = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\\" \
"\\\\\\\\\\\n\n\n\n\nbbbbbb"
  c = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa" \
"\M-\C-abbbbbbbbbbbbb"
  d = "ééééééééééééééééé 日本日本日本日本日本日本日本日本 " \
"日本日本日本日本日本日本日本日本日本日本日本日本日本日本"
  [a, b, c, d]
end

def lines
  a = "short
    last line of the string aaaaaaaaaaaaaaaaaaaaaa " \
"bbbbbbbbbbbbbbbbbbbbbb ccccc"
  b = "short \
    aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa bbbbbbbbbbbbbbbbbbbbbb"
  c = 'aaaaaaaaaaaaaaaaaaaaaaaaa bbbbbbb' 'cccccccccccccc' \
'c dddddddddddddddd eeeeeeee'
  [a, b, c]
end

def negative_literals
  [- 1, 2]
  foo
  puts
end
