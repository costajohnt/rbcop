class Early
  step :a

  step :b
end
class S
  include Service::Base

  policy :a

  model :b


  step :c # d

  step :d
  # comment

  step :e

  # comment
  step :f

  try { step :g }

  step :h

  try do
    step :i

    step :j
  end

  step :k

  foo :l

  step :m
  	
  step :n
  　
  step :o

  -> { 1 }

  step :p, <<~X

    a
  X
  step :q

  x.step :r

  step(:s)

  step(:t) { 1 }

  step :u

  super { 1 }

  step :v

  try { _1 }

  step :w, 1,
    2

  step :x

  step :y if z

  step :z; step :aa

  x&.step :bb

  step :cc

  transaction do
    begin
      step :dd

      step :ee
    end
    if x
      step :ff

      step :gg
    end
    (step :hh

    step :ii)
  end
  lock { |a|
    step :jj

    step :kk
  }
  it.each { it; step :ll

  step :mm }
  def x
    step :nn

    step :oo
  end
end
step :pp

step :qq

