use crate::helpers::discourse as d;
use crate::prelude::*;

pub const NAME: &str = "Discourse/NoAddReferenceOrAliasesActiveRecordMigration";
pub static COP: NoAddReferenceOrAliasesActiveRecordMigration = NoAddReferenceOrAliasesActiveRecordMigration;
pub struct NoAddReferenceOrAliasesActiveRecordMigration;

const MSG: &str = "\
AR methods add_reference, add_belongs_to, t.references, and t.belongs_to are
high-risk for large tables and have too many background magic operations.
Instead, write a disable_ddl_transactions! migration and write custom SQL to
add the new column and CREATE INDEX CONCURRENTLY. Use the IF NOT EXISTS clause
to make the migration re-runnable if it fails partway through.
";

impl Cop for NoAddReferenceOrAliasesActiveRecordMigration {
    fn kinds(&self) -> &'static [usize] {
        d::SEND_KINDS
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let Some(send) = d::on_send(cx, node) else { return };
        if (send.bare() && send.is(&["add_reference", "add_belongs_to"]))
            || (send.is(&["references", "belongs_to"])
                && send.receiver.as_ref().is_some_and(|r| {
                    helpers::node_types::lvar_name(r).is_some() && !helpers::node_types::is_legacy_numbered_read(cx, r)
                })) {
            cx.add(send.range.0, send.range.1, MSG);
        }
    }
}
