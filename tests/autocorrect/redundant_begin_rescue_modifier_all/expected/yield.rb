# frozen_string_literal: true

def each_item
  yield begin
    load_item
  rescue StandardError
    nil
  end
end

def cfg
  @cfg ||= begin
    load
  rescue StandardError
    {}
  end
end
