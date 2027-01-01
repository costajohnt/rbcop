# frozen_string_literal: true

foo(
  # first
  frames:
      if version < 4
        [
          # first
          1
        ]
      else
        [
          # second
          2
        ]
      end
)

# why
# else on the next line
# above the else branch
[
  if baz
    1
  else
    2
  end
]

def qux(cond)
  # kept
  # also kept
  if cond
    1
  else
    [
      # not copied
      2
    ]
  end
end
