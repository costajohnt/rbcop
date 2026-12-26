# frozen_string_literal: true

def each_item
  yield begin load_item rescue nil end
end

def cfg
  @cfg ||= begin
    load rescue {}
  end
end
