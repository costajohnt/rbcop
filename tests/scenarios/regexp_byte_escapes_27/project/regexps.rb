a = /[\xdfz]+/
b = /\x9F/i
c = /\xC3\xA9|\303\251/
d = /\xff/n
e = /\xC3\n/
f = %r{\xE2\x82/}
g = /\377(a)\1/
h = /(?#\xC3)a/
i = /a # \xC3/x
j = /a [#\xC3]/x
k = /\xC3é/
l = /\xff#{k}/
m = /\p{Foo}\xff/
n = /\xff[b-a]/
o = /\xE2\x82\d/
q = /\xC3\xA9\\
\x9F/
r = /(?#\xC3/
p a, b, c, d, e, f, g, h, i, j, k, l, m, n, o, q, r
