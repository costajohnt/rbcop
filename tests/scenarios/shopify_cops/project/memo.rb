# frozen_string_literal: true

# Lint/NoReturnInMemoization
class Memo
  def a
    @a ||= begin
      return 1 if x

      2
    end
  end

  def b
    @b = begin
      return if x

      compute
    end
  end

  def c
    @c &&= begin
      return @c.to_s if x

      value
    end
  end

  def d
    @d += begin
      return 1 if x

      value
    end
  end

  def e
    e ||= begin
      return 1 if x

      value
    end
    e
  end

  def f
    f = begin
      return 1 if x

      value
    end
    f
  end

  def g
    f = 1
    f += begin
      return 1 if x

      value
    end
    f
  end

  def h
    @@h ||= begin
      return 1 if x

      value
    end
    $h &&= begin
      return 2 if x

      value
    end
    self.h ||= begin
      return 5 if x

      value
    end
    h[1] ||= begin
      return 6 if x

      value
    end
    foo&.h &&= begin
      return 7 if x

      value
    end
  end

  def i
    @i ||= (return 1 if x)
    @i ||= if x
      return 1 if x

      value
    end
    @i ||= begin
      [1].each { |y| return y }
      -> { return 2 }
      def inner
        return 3 if x

        value
      end
      proc do
        begin
          return 4 if x

          value
        end
      end
    end
  end

  def j
    @j = (@k ||= begin
      return 1 if x

      value
    end)
    @l, @m = begin
      return 1 if x

      value
    end
    @n = foo(begin
      return 1 if x

      value
    end)
    @o ||= [begin; return 1 if x; 2; end, begin; 2; end]
  end

  def k
    @k ||= begin
      x
    rescue StandardError
      return nil if x

      value
    ensure
      y
    end
    @k2 ||= foo do
      return 1 if x

      value
    rescue StandardError
      return 2 if x

      value
    end
    @k3 = begin
      x
    end while (return 5 if x)
    @k4 ||= begin
      return 1 if x

      value
    end until y
    @k5 ||= "a#{begin; return 1 if x; 2; end}"
    @k6 = begin return if x; 1 end
  end

  def l
    begin
      return 1 if x

      value
    end
    x ||= y
    @x.y ||= begin
      loop { break }
    end
    @p ||= begin
      begin
        return 1 if x

        value
      end
    end
  end

  def m(a = (@a ||= begin; return 1 if x; 2; end))
    a
  end

  def n
  @method_level ||= begin
    return 1 if x

    value
  end
  @@cv = begin
    return 1 if x

    value
  end
  $gv = begin
    return 1 if x

    value
  end
  foo.bar = begin
    return 1 if x

    value
  end
  @op <<= begin
    return 1 if x

    value
  end
  @op2 -= begin return 1 unless x; 2 end
  x.y += begin
    return 1 if x

    value
  end
  @@z += begin
    return 1 if x

    value
  end
  end
end

H ||= begin
  return 3 if x

  value
end
A::H ||= begin
  return 4 if x

  value
end
A::H &&= begin
  return 4 if x

  value
end
@top ||= begin
  return 5 if x

  value
end
