# frozen_string_literal: true

# standard-performance 1.9.0 as released: lib and config whole, with the dependencies of its gemspec.
Gem::Specification.new do |s|
  s.name = "standard-performance"
  s.version = "1.9.0"
  s.summary = "Standard Ruby Plugin providing configuration for rubocop-performance"
  s.authors = ["Justin Searls"]
  s.license = "MIT"
  s.metadata = { "default_lint_roller_plugin" => "Standard::Performance::Plugin" }
  s.add_dependency "lint_roller", "~> 1.1"
  s.add_dependency "rubocop-performance", "~> 1.26.0"
end
