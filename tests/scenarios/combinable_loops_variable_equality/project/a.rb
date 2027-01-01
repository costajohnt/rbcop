for self.x in [1] do a end
for self::x in [1] do b end
q
for self.x in [1] do a end
for self&.x in [1] do b end
q
for a.b.x in [1] do a end
for a::b::x in [1] do b end
q
for A.x in [1] do a end
for A::x in [1] do b end
q
for A.x in [1] do a end
for ::A.x in [1] do b end
q
for self.x in [1] do a end
for self. x in [1] do b end
q
for self.x in [1] do a end
for self.y in [1] do b end
q
for a[1] in [1] do a end
for a[ 1 ] in [1] do b end
q
for a[1] in [1] do a end
for a[2] in [1] do b end
q
for a[b.c] in [1] do a end
for a[b::c] in [1] do b end
q
for a.b(1).x in [1] do a end
for a::b(1)::x in [1] do b end
q
for a.B().x in [1] do a end
for a::B().x in [1] do b end
q
for A::B in [1] do a end
for ::A::B in [1] do b end
q
for A::B in [1] do a end
for A:: B in [1] do b end
q
for i, j in [1] do a end
for (i, j) in [1] do b end
q
for i, j in [1] do a end
for i,j in [1] do b end
q
for (i, j) in [1] do a end
for (i,  j) in [1] do b end
q
for i, (j, k) in [1] do a end
for i, (j,k) in [1] do b end
q
for i, *j in [1] do a end
for i, * j in [1] do b end
q
for i, * in [1] do a end
for i,* in [1] do b end
q
for i, in [1] do a end
for i in [1] do b end
q
for i, in [1] do a end
for i, * in [1] do b end
q
for *i in [1] do a end
for * i in [1] do b end
q
for @a in [1] do a end
for @a in [1] do b end
q
for $a in [1] do a end
for $b in [1] do b end
q
for i, self.x in [1] do a end
for i, self::x in [1] do b end
q
for @@a in [1] do a end
for @a in [1] do b end
q
