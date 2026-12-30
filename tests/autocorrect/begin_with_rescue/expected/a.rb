# frozen_string_literal: true

def one
  begin
    !!foo
  rescue StandardError
    false
  end
end

def two
  begin
    !!foo
  ensure
    bar
  end
end

def three
  begin
    foo
  rescue StandardError
    !!bar
  else
    !!baz
  ensure
    !!qux
  end
end

def four
  begin
    !foo.nil?
    bar
  end
end

def five
  begin
    foo
    !!bar
  end
end

def six
  begin
    { a: !foo.nil? }
  end
end

def seven
  (!foo.nil?
   bar)
end

def eight
  (foo
   !!bar)
end

def nine
  baz
  begin
    !!foo
  rescue StandardError
    false
  end
end

def ten
  begin
    if foo
      !bar.nil?
    end
  rescue StandardError
    !!baz
  end
end

def eleven
  begin
  rescue StandardError
    !!baz
  end
end

define_method(:twelve) do
  begin
    !!foo
  rescue StandardError
    false
  end
end

def thirteen
  x = begin
    !!foo
  rescue StandardError
    false
  end
end

def fourteen
  begin
    [!!foo, 1]
  end
end

def fifteen
  begin
    !!foo
  rescue StandardError
    false
  end
rescue IOError
  !!bar
end

data = fetch rescue begin
  one
rescue Foo
  two
end

data = fetch rescue begin
  one
rescue Foo
  two
end

data = fetch rescue begin
  one
ensure
  two
end

data = fetch rescue begin
  one
  two
end

data = fetch rescue (one
  two)

fetch rescue
        begin
          one
        rescue Foo
          two
        end

fetch rescue
        begin
          one
        rescue Foo
          two
        end

while foo
  begin
    one
  rescue Foo
    two
  end
end

items.each do |i|
  begin
    one
  ensure
    two
  end
end
