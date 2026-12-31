# frozen_string_literal: true

Dir.chdir("a")
puts Time.new
fab!(:user) { Fabricate(:user) }
