//! Acme/NotPorted, from cops/not_ported.rb:7
//! A stub: RuboCop runs this cop until its line in main.rs is uncommented.

use rbcop::prelude::*;

#[allow(dead_code)]
pub struct NotPorted;

impl Cop for NotPorted {
    fn correctable(&self) -> bool {
        false
    }
}
