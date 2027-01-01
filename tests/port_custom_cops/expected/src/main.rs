//! rbcop with the cops of acme, ported from Ruby (docs/porting-custom-cops.md in rbcop).

mod acme_comment_length;
mod acme_no_sleep;
mod acme_not_ported;
mod style_loud;

use rbcop::{Plugin, Registered};

#[cfg(target_os = "linux")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// The ported cops. RuboCop runs every other cop of default.yml: uncomment a line once its port
/// matches RuboCop (scripts/port-custom-cops/parity.sh in rbcop).
#[rustfmt::skip]
const PORTED: &[Registered] = &[
    // Registered { name: "Acme/NoSleep", cop: &acme_no_sleep::NoSleep },
    // Registered { name: "Acme/CommentLength", cop: &acme_comment_length::CommentLength },
    // Registered { name: "Acme/NotPorted", cop: &acme_not_ported::NotPorted },
];

const PLUGIN: Plugin = Plugin {
    name: "rubocop-acme",
    version: env!("CARGO_PKG_VERSION"),
    default_yml: include_str!("../default.yml"),
    cops: PORTED,
};

fn main() -> std::process::ExitCode {
    if let Err(e) = rbcop::register(&[PLUGIN]) {
        eprintln!("{e}");
        return 2.into();
    }
    rbcop::cli::main()
}
