# frozen_string_literal: true

Jobs.expects(:enqueue)
Jobs.expects(:enqueue_in).never
Jobs.expects(:"enqueue")
Jobs.expects(:enqueue, 1)
Jobs&.expects(:enqueue)
::Jobs.expects(:enqueue)
Jobs.expects("enqueue")
Jobs.expects(:enqueue) { 1 }
Jobs.expects :enqueue do |x|
  Dir.chdir("a") { FileUtils.cd("b") }
end
Dir.chdir
::Dir.chdir("x")
Dir&.chdir("x")
Dir.chdir ||= 1
Dir.chdir, b = 1, 2
FileUtils.cd "x", verbose: true do
  Time.new
end
Time.new.utc
Time.new(1)
Time.new { 1 }
Time.new(&blk)
::Time.new
Time.new += 1
Nokogiri::HTML.fragment("x")
Nokogiri::HTML.fragment
::Nokogiri::HTML.fragment("x")
Nokogiri::HTML5.fragment("x")
Nokogiri::HTML::fragment("x")
URI.escape("a")
URI.encode("a")
URI.unescape("a")
URI.decode "a"
::URI.decode("a")
URI::encode(x)
PDF::Reader.new("a")
::PDF::Reader.open("a") { |r| r }
PDF::Reader&.new
X::PDF::Reader.new
PDF::Reader.read("a")
Foo.reset_column_information
reset_column_information
Foo&.reset_column_information
Foo.reset_column_information ||= 2
Foo.reset_column_information(1) { 3 }
Rails.configuration.multisite = true
Rails.configuration.multisite = a = false
::Rails.configuration.multisite = true
Rails.configuration.multisite, b = 1, 2
Rails.configuration.multisite ||= true
Rails.configuration(1).multisite = true
JSON.parse(response.body)
::JSON.parse(response.body)
JSON.parse(response.body, symbolize_names: true)
JSON.parse(response&.body)
JSON.parse(response.body) { 1 }
JSON.parse(response().body())
JSON.parse(response.body { 1 })
