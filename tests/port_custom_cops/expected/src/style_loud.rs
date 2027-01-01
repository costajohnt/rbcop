//! Style/Loud, from cops/loud.rb:7
//! Not portable yet: rbcop::register refuses cops in the Style department (or the Ruby
//! file has another cop that is in such a department), so the config still requires the file.

use rbcop::prelude::*;

#[allow(dead_code)]
pub struct Loud;

impl Cop for Loud {
    fn correctable(&self) -> bool {
        false
    }
}
