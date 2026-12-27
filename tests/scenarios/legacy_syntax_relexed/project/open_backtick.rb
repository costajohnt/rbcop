def up
  connection.execute(<<~SQL`.squish)
    SELECT 1
  SQL
end
