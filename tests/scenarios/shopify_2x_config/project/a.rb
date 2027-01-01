# frozen_string_literal: true

class Memo
  ODD = proc { |n| n.odd? }

  def a
    @a ||= begin
      return 1 if x

      2
    end
  end

  def b(x)
    case x
    when ODD then 'odd'
    when 2 then 'two'
    end
  end

  def c(list)
    list.map do |item| item.to_s end
    puts 'single' if list.empty? and list.frozen?
    x = list.size > 1 ? (list.size > 2 ? 1 : 2) : 3
    x
  end
end
