Net::HTTP.start("h") do |http|
  http.use_ssl = true
  http.open_timeout = 1
  http.read_timeout = 2
  http&.verify_mode = 3
  other.use_ssl = true
  http.use_ssl, x = 1, 2
  http.use_ssl ||= true
  foo { http.key = 3 }
  foo { |http| http.key = 3 }
end
Net::HTTP.new("h").start { |http, b| http.ca_file = 1 }
Net::HTTP.new("h") { 1 }.start { |http| http.ca_file = 1 }
HTTP.start { |h| h.cert = 1 }
x::HTTP.start { |h| h.cert = 1 }
Net::HTTP.start { |h = 1| h.cert = 1 }
Net::HTTP.start { |(h, i)| h.cert = 1 }
Net::HTTP.start { |h; z| h.cert = 1 }
Net::HTTP.start { |*h| h.cert = 1 }
Net::HTTP.start { _1.cert = 1 }
Net::HTTP.start { it.cert = 1 }
Net::HTTP.start { |h| }
Net::HTTP&.start { |h| h.cert = 1 }
Net::HTTP.start("a") { |h| Net::HTTP.start("b") { |h| h.cert = 1 } }
Net::HTTP.start { |h,| h.cert = 1 }
