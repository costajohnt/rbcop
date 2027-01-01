use crate::helpers::discourse as d;
use crate::prelude::*;

pub const NAME: &str = "Discourse/NoResetColumnInformationInMigrations";
pub static COP: NoResetColumnInformationInMigrations = NoResetColumnInformationInMigrations;
pub struct NoResetColumnInformationInMigrations;

const MSG: &str = "ActiveRecord::ModelSchema.reset_column_information is not thread-safe \
     and we run migrations concurrently on multisite clusters. Using this \
     method also means ActiveRecord methods are being used in migration \
     which is discouraged at Discourse. Instead, you should write SQL in your migrations instead.";

impl Cop for NoResetColumnInformationInMigrations {
    fn kinds(&self) -> &'static [usize] {
        d::SEND_KINDS
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let Some(send) = d::on_send(cx, node) else { return };
        if send.is(&["reset_column_information"]) {
            cx.add(send.range.0, send.range.1, MSG);
        }
    }
}
