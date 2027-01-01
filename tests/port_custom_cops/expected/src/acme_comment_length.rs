//! Acme/CommentLength, from cops/acme.rb:23
//! A stub: RuboCop runs this cop until its line in main.rs is uncommented.

use rbcop::prelude::*;

#[allow(dead_code)]
pub struct CommentLength;

impl Cop for CommentLength {
    fn correctable(&self) -> bool {
        false
    }
}
