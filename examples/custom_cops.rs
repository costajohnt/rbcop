//! A linter of rbcop's cops and a project's own (docs/custom-cops.md):
//! `cargo run --example custom_cops -- app/`, in a project whose .rubocop.yml has
//! `plugins: [rubocop-acme]`. tests/custom_cops.rs tests it.

use rbcop::prelude::*;
use rbcop::{Plugin, Registered};

/// A node cop with a correction: `sleep` in a test.
struct NoSleep;

impl Cop for NoSleep {
    fn correctable(&self) -> bool {
        true
    }

    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE]
    }

    fn restrict_on_send(&self) -> &'static [&'static str] {
        &["sleep"]
    }

    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let call = node.as_call_node().unwrap();
        let (Some(name), None) = (call.message_loc(), call.receiver()) else { return };
        let replacement = cx.cfg.str("Replacement").unwrap_or("travel").to_string();
        let (start, end) = (name.start_offset(), name.end_offset());
        cx.add_fix(start, end, format!("Use `{replacement}`, not `sleep`."), |c| c.replace(start, end, &replacement));
    }
}

/// A file cop: comment blocks longer than `Max`.
struct CommentLength;

impl Cop for CommentLength {
    fn on_file(&self, cx: &mut Cx) {
        let max = cx.cfg.int("Max").unwrap_or(3) as usize;
        let src = cx.src;
        for block in src.comments.chunk_by(|a, b| src.line_of(a.start) + 1 == src.line_of(b.start)) {
            if block.len() > max {
                let message = format!("Comment has {} lines (max {max}).", block.len());
                cx.add(block[0].start, block[block.len() - 1].end, message);
            }
        }
    }
}

pub const ACME: Plugin = Plugin {
    name: "rubocop-acme",
    version: "1.2.3",
    default_yml: "\
Acme/NoSleep:
  Description: Tests must not sleep.
  Enabled: true
  Replacement: travel
  Include:
    - '**/test/**/*.rb'

Acme/CommentLength:
  Description: Comments must be short.
  Enabled: true
  Max: 3

# Only the Ruby gem has this one: with it enabled, rbcop has RuboCop run it.
Acme/NotPorted:
  Description: Still in Ruby.
  Enabled: false
",
    cops: &[
        Registered { name: "Acme/NoSleep", cop: &NoSleep },
        Registered { name: "Acme/CommentLength", cop: &CommentLength },
    ],
};

fn main() -> std::process::ExitCode {
    if let Err(e) = rbcop::register(&[ACME]) {
        eprintln!("{e}");
        return 2.into();
    }
    rbcop::cli::main()
}
