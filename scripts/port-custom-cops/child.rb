# frozen_string_literal: true

# Loaded by parity.sh into the RuboCop that the binary starts: writes down which cops of --except that
# process ran all the same, because the config loaded a Ruby class for them (RbcopFiles in
# src/fallback_formatter.rb). Those were not run by the ports.
at_exit do
  taken = defined?(RbcopFiles) ? RbcopFiles::FOREIGN.map(&:cop_name) : []
  File.write(ENV.fetch('PARITY_TAKEN'), taken.join("\n"))
end
