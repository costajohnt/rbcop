//! The `rbcop` binary: src/cli.

// musl's malloc is a bottleneck for the worker threads, and glibc's is slower than mimalloc too
// (#781); macOS keeps the system allocator.
#[cfg(target_os = "linux")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() -> std::process::ExitCode {
    rbcop::cli::main()
}
