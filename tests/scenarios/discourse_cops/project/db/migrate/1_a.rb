class A < ActiveRecord::Migration[7.0]
  def up
    add_reference :a, :b
    add_belongs_to(:a, :b)
    x.add_reference :a
    create_table :c do |t|
      t.references :d
      t.belongs_to :e, index: true
      t&.references :d
      t.references
      @t.references :d
      u.references :d
    end
    create_table(:c) { _1.references :d }
    create_table(:c) { it.references :d }
    add_reference { 1 }
    Foo.reset_column_information
  end
end
