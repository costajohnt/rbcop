Zip::File.open("a")
Zip::File.open("a", create: true) { |z| z }
Zip::File.open("a", create: false)
Zip::File.open("a", { create: true })
Zip::File.open("a", "create" => true, :create => true)
Zip::File.open("a", create: (true))
::Zip::File.new("a", **opts)
Zip::File.foreach("a") do |e|
  Zip::InputStream.open("b", create: true)
end
Zip::InputStream.new(x)
Zip::File&.open("a")
A::Zip::File.open("a")
Zip::File.open_buffer(io)
Zip::File.read("x")
Zip::File.new&.open
