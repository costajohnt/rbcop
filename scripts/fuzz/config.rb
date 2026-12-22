# Variant <k> of config/all-cops.yml: every cop on with non-default options.
# usage: ruby scripts/fuzz/config.rb <k> > <config.yml>
# Each Enforced*Style takes its k-th other supported value. Odd variants also flip the boolean options,
# even ones halve the Max/Min numbers. 0 is the default configuration.
require 'yaml'

# Lint/Syntax takes no options; Style/Copyright needs a Notice that matches its AutocorrectNotice.
SKIPPED = %w[Lint/Syntax Style/Copyright].freeze
# Not options of the cop's own.
COMMON = %w[Enabled Safe SafeAutoCorrect AutoCorrect].freeze

k = Integer(ARGV[0] || abort('usage: config.rb <k>'))
defaults = YAML.unsafe_load_file(File.expand_path('../../config/default.yml', __dir__))

def other_styles(cop, k)
  cop.each_with_object({}) do |(key, values), out|
    option = key.sub('Supported', 'Enforced').sub('Styles', 'Style')
    next unless key.start_with?('Supported') && values.is_a?(Array) && cop[option].is_a?(String)

    others = values.map(&:to_s) - [cop[option]]
    out[option] = others[(k - 1) % others.size] if others.any?
  end
end

def other_values(cop, k)
  cop.except(*COMMON).each_with_object({}) do |(key, value), out|
    if k.odd?
      out[key] = !value if [true, false].include?(value)
    elsif value.is_a?(Integer) && key.match?(/Max|Min/)
      out[key] = [value / 2, 1].max
    end
  end
end

config = { 'AllCops' => { 'EnabledByDefault' => true, 'NewCops' => 'enable', 'SuggestExtensions' => false } }
if k.positive?
  defaults.each do |name, cop|
    next if !name.include?('/') || !cop.is_a?(Hash) || SKIPPED.include?(name)

    options = other_styles(cop, k).merge(other_values(cop, k))
    config[name] = options if options.any?
  end
end
puts config.to_yaml
