case x
when /\Ab(.*)/
  fu = 1 if /\A-n/ =~ $1
when /(a)(b)/
  /(c)/ =~ $2
  $2
when /\A(.)/
  /(?<n>c)/ =~ $1
  foo if /c/ =~ foo($1)
end
/a/ =~ ENV['P']; $1
/(a)/ =~ b; $2
/(a)/ =~ b.gsub(/c/, ''); $1
/a#{b}/ =~ c; $1
foo =~ /(a)(?(1)b|c)/ && $2
foo =~ /(?<a>a)(?(<a>)b|c)(?<d>e)/ && $3
