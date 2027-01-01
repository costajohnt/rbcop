# frozen_string_literal: true

# rubocop-shopify 2.18.0 as released: rubocop.yml, rubocop-cli.yml and lib whole. It has no cops
# and is no plugin: a project uses it through its config file alone.
Gem::Specification.new do |s|
  s.name = "rubocop-shopify"
  s.version = "2.18.0"
  s.summary = "Shopify's style guide for Ruby."
  s.authors = ["Shopify Engineering"]
  s.license = "MIT"
  s.add_dependency "rubocop", "~> 1.62"
end
