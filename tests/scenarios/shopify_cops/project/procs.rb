# frozen_string_literal: true

# Style/ProcCaseWhen
EVEN = ->(n) { n.even? }
ODD = proc { |n| n.odd? }
BIG = lambda { |n| n > 10 }.freeze
NEWP = Proc.new { |n| n > 10 }
ROOT = ::Proc.new { |n| n > 10 }
ONE = 1
NAME = 'name'.freeze
ALIAS = ODD
RANGE = (1..2)
NUMBERED = proc { _1 > 1 }
IT = proc { it > 1 }
LATER_OVERWRITTEN = proc { |n| n }
LATER_OVERWRITTEN = Object.new
module Deep
  NESTED = proc { |n| n }
  Deep::PATH = lambda { |n| n }
  ::TOP = proc { |n| n }
end
OR_ASSIGNED ||= proc { |n| n }
MULTI_A, MULTI_B = proc { |n| n }, proc { |n| n }
ARGS = proc(1) { |n| n }
SAFE = Proc&.new { |n| n }
OTHER = Foo.new { |n| n }
LAMBDA_ARG = lambda(&blk)
SELF_PROC = self.proc { |n| n }

def check(x)
  case x
  when proc { |n| n > 1 } then 1
  when 2 then 2
  end

  case x
  when lambda { |n| n > 1 } then 1
  when Proc.new { |n| n > 2 } then 2
  when ::Proc.new { |n| n > 3 } then 3
  end

  case x
  when ->(n) { n > 1 } then 1
  when 2 then 2
  end

  case x
  when proc { |n| n > 1 } then 1
  when Integer then 2
  end

  case x
  when proc { |n| n > 1 } then 1
  when 1..2 then 2
  end

  case x
  when proc { |n| n > 1 }, 1, :a, 'b', nil, true, false, 1.0, 1r, 1i then 1
  end

  case x
  when proc { |n| n > 1 }, /re/ then 1
  end

  case x
  when proc { |n| n > 1 }, "a#{x}" then 1
  end

  case x
  when ODD then 1
  when ONE then 2
  end

  case x
  when EVEN then 1
  when ONE then 2
  end

  case x
  when BIG then 1
  when NAME then 2
  when NEWP, ROOT then 3
  end

  case x
  when ALIAS then 1
  end

  case x
  when ODD, RANGE then 1
  end

  case x
  when NUMBERED then 1
  when IT then 2
  end

  case x
  when NUMBERED then 1
  end

  case x
  when IT then 1
  end

  case x
  when LATER_OVERWRITTEN then 1
  when ODD then 2
  end

  case x
  when NESTED then 1
  when Deep::NESTED then 2
  when ::NESTED then 3
  when PATH, TOP then 4
  end

  case x
  when OR_ASSIGNED then 1
  when ODD then 1
  end

  case x
  when MULTI_A then 1
  when ODD then 1
  end

  case x
  when ARGS, ODD then 1
  end

  case x
  when SAFE, ODD then 1
  end

  case x
  when OTHER, ODD then 1
  end

  case x
  when LAMBDA_ARG, ODD then 1
  end

  case x
  when SELF_PROC, ODD then 1
  end

  case x
  when DEFINED_BELOW then 1
  end

  case x
  when UNKNOWN, ODD then 1
  end

  case
  when proc { |n| n > 1 } then 1
  end

  case x
  when proc { |n| n > 1 }.freeze then 1
  when 'a'.freeze then 2
  when ODD.freeze then 3
  when :a.freeze(1) then 4
  end

  case x
  when proc { |n| n > 1 }&.freeze then 1
  end

  case x
  when proc { |n| n > 1 }.freeze.freeze then 1
  end

  case x
  when freeze then 1
  when ODD then 2
  end

  case x
  when (proc { |n| n > 1 }) then 1
  end

  case x
  when *[proc { |n| n > 1 }] then 1
  end

  case x
  when proc do |n| n > 1 end then 1
  when -1, +2, -1.5, __FILE__, __LINE__, :"a", :"a#{x}", 'a' 'b', ?c then 2
  end

  case x
  when proc { |n| n > 1 }
    1
  when "multi
line"
    2
  end

  case x
  when proc { |n| n > 1 } then 1
  when <<~TEXT then 2
    heredoc
  TEXT
  end

  case x
  when proc { |n| n > 1 } then 1
  when __dir__, __method__ then 2
  end

  case x
  when proc { _1 > 1 } then 1
  when proc { it > 1 } then 2
  end

  case x
  when proc { it > 1 } then 2
  end

  case x
  when lambda { _1 > 1 } then 1
  end

  case x
  when proc(&blk) then 1
  when proc then 2
  when proc {} then 3
  end

  case x
  when proc() { |n| n } then 1
  when lambda() {} then 1
  when Proc.new() {} then 1
  end

  case x
  when Proc.new(1) { |n| n } then 1
  end

  case x
  when Foo::Proc.new { |n| n } then 1
  end

  case x
  when proc { |n| n } then 1
  else 2
  end

  case x
  in Integer then 1
  end

  v = case x
      when ODD then case x
                    when EVEN then 1
                    when proc { 1 } then 2
                    end
      end
  v
end

DEFINED_BELOW = proc { |n| n }
