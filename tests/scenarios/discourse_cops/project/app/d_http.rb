require "open-uri"
require "excon"
require "faraday" if x
require("faraday/retry")
require 'net/http'
Kernel.require "excon"
Net::HTTP.get(x)
::Net::HTTP.start(1) { |h| Net::HTTP }
A::Net::HTTP
Net::HTTP::Get
Faraday.new
Faraday::Error
Faraday::Adapter::NetHttp
Faraday::Connection
::Excon::Error
Excon::Response
class Faraday::Error; end
class Faraday < Excon; end
module Faraday::Logging; end
Faraday::Error = 1
Faraday::TimeoutError ||= 1
Faraday = 1
::Faraday = 1
Net::HTTP = 2
Faraday::SSLError, b = 1
begin; rescue Faraday::ConnectionFailed, Excon::Foo => e; end
x::Error
URI.open("a")
::URI.open("a") { |f| f }
URI&.open("a")
URI.parse("a").open
URI.join("a", "b").open(1)
URI.parse("a")&.open
URI&.parse("a").open
URI("a").open
URI("a").open { 1 }
URI("a") { 1 }.open
x.URI("a").open
URI.parse("a") { 1 }.open
URI.open ||= 3
