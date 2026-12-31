//! Acme/NoSleep, from cops/acme.rb:7
//! A stub: RuboCop runs this cop until its line in main.rs is uncommented.

use rbcop::prelude::*;

#[allow(dead_code)]
pub struct NoSleep;

impl Cop for NoSleep {
    fn correctable(&self) -> bool {
        true
    }
}
