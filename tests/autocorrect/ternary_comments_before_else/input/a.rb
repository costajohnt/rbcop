# frozen_string_literal: true

foo(
  frames:
    version < 4 ? [
      # first
      1
    ] : [
      # second
      2
    ]
)

bar = [
  baz ? # why
    1 : # else on the next line
    # above the else branch
    2 # after
]

def qux(cond)
  return cond ? # kept
    1 :
    # also kept
    [
      # not copied
      2
    ]
end
