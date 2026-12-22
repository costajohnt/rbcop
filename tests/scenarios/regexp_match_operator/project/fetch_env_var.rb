y if /a/ =~ ENV['P']
x unless /a:/ =~ ENV['P']
y if /(?<v>a)/ =~ ENV['P']
y if ENV['P'] =~ /a/
y if /a#{b}/ =~ ENV['P']
z = /a/ =~ ENV['P']
/a/ =~ ENV['P']
/a/ =~ ENV['P'] ? 1 : 2
y while /a/ =~ ENV['P']
y if !(/a/ =~ ENV['P'])
y if z && /a/ =~ ENV['P']
if /a/ =~ ENV['P']
  ENV['P']
  ENV['Q']
end
y if %r{a}i =~ ENV['P']
y if /a/ =~ foo(ENV['P'])
y if foo(ENV['P'])
y if /a/.match?(ENV['P'])
