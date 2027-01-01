# Your own cops, in Rust

A project can link its own cops into rbcop and run them next to the built-in ones, in the same
process. They need no RuboCop and no Ruby. (Cops left in Ruby still work: rbcop hands them to
RuboCop, see [known-gaps.md](known-gaps.md).)

You build your own binary: a crate that depends on rbcop, registers your plugin and calls rbcop's
command line. There is no plugin file for the stock `rbcop` binary to load.

## The crate

```toml
[package]
name = "acme-rbcop"
version = "1.0.0"
edition = "2024"

[dependencies]
rbcop = "=0.11.0" # exact: see "What may change"

# rbcop's own binary uses it on Linux; the system allocators slow the worker threads down.
# Keep it on the version line your rbcop release uses: 0.1 up to rbcop 0.8.1, 3.7 after that.
# Cargo cannot link two, so it falls back to a very old mimalloc that needs cmake to build.
[target.'cfg(target_os = "linux")'.dependencies]
mimalloc = { version = "0.1", default-features = false }

[profile.release]
lto = "thin"
```

```rust
use rbcop::prelude::*;
use rbcop::{Plugin, Registered};

#[cfg(target_os = "linux")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

struct NoSleep;

impl Cop for NoSleep {
    fn kinds(&self) -> &'static [usize] {
        &[kind::CALL_NODE]
    }
    fn restrict_on_send(&self) -> &'static [&'static str] {
        &["sleep"]
    }
    fn on_node(&self, cx: &mut Cx, node: &Node) {
        let (start, end) = send_range(&node.as_call_node().unwrap());
        cx.add(start, end, "Do not sleep.");
    }
}

const ACME: Plugin = Plugin {
    name: "rubocop-acme",
    version: env!("CARGO_PKG_VERSION"),
    default_yml: include_str!("../default.yml"),
    cops: &[Registered { name: "Acme/NoSleep", cop: &NoSleep }],
};

fn main() -> std::process::ExitCode {
    if let Err(e) = rbcop::register(&[ACME]) {
        eprintln!("{e}");
        return 2.into();
    }
    rbcop::cli::main()
}
```

`default.yml` is what a plugin gem has as `config/default.yml`: an entry for every cop, with its
defaults.

```yaml
Acme/NoSleep:
  Description: Tests must not sleep.
  Enabled: true
  Include:
    - '**/test/**/*.rb'
```

A config turns the plugin on as it would the gem:

```yaml
plugins:
  - rubocop-acme
```

From there its cops are like any other plugin's: `# rubocop:disable Acme`, `--only`,
`--show-cops`, `-a`, config validation and the result cache all know them. A config without the
`plugins:` entry gets no custom cops.

### Departments

A cop's name says its department. It can be one of your own (`Acme/NoSleep`), or one that exists
already: RuboCop's (`Lint/Mine`, `Style/Mine`) or that of a plugin rbcop has (`Rails/Mine`). There
your cop is one of the department's, as in RuboCop with the Ruby cop loaded:

- `Lint: Enabled: false`, `Lint: Exclude`, `Lint: Severity`, `# rubocop:disable Lint`, `--only Lint`
  and `--except Lint` cover it, and its default severity is the department's.
- `--show-cops` lists it by name among the department's cops, and formatters that go by registration
  order (`junit`) after those of RuboCop and of the plugins loaded before yours.
- `Rails/Mine` runs whether or not the config loads rubocop-rails. Without it, a config that names
  `Rails/Mine` is an error, as in RuboCop: the `Rails` department "has been extracted to the
  `rubocop-rails` gem".

`register` refuses a name RuboCop or a plugin rbcop has already uses, whether or not a config loads
that plugin. A new rbcop release can bring such a cop: `register` then fails, and the message names it.
Rename yours, or remove it if the new one does the same.

[examples/custom_cops.rs](../examples/custom_cops.rs) is a complete program, with a correction, a
cop that reads comments, and tests. Cops shared by several projects, or helpers shared by several
cops, are ordinary crates: `register` takes a list of plugins.

## Writing a cop

[porting-cops.md](porting-cops.md) is the guide rbcop's own cops follow: "Writing the cop",
"Autocorrect", and how parser's nodes map to Prism's. There is no node pattern matcher: a
`def_node_matcher` becomes a few checks on the node's fields.

- `kinds` and `restrict_on_send` choose the nodes `on_node` gets.
- `on_file` runs once per file, after them: comments are `cx.src.comments`.
- `cx.cfg` has the cop's options, `cx.add` and `cx.add_fix` report.
- A cop is shared by all threads. What it collects in one file goes in `cx.state::<T>()`.

## Testing

`rbcop::testing::CopTest` runs one cop as RuboCop's `expect_offense` does:

```rust
#[test]
fn no_sleep() {
    let cop = CopTest::new(&ACME, "Acme/NoSleep").path("test/a_test.rb");
    cop.expect_offense("\
sleep 1
^^^^^^^ Do not sleep.
");
    cop.expect_no_offenses("wait 1\n");
}
```

`path` places the source, which a cop with an `Include` needs. `config` sets options, `expect_correction` also checks what `-A` writes, and `[...]` at the end of
a message matches the rest of it.

## Moving from Ruby, a cop at a time

[porting-custom-cops.md](porting-custom-cops.md) is the procedure for cops a project `require:`s from
its own Ruby files: a script writes the crate, another compares each port with RuboCop, and a brief
hands the job to a coding agent. What follows is what it rests on, and what a gem needs.

- While the gem `rubocop-acme` still has cops you have not ported, keep their entries in
  `default_yml`. RuboCop runs a cop that has an entry but no Rust, and rbcop runs the ported ones.
  This needs a real gem, in the Gemfile with `path:` if it lives in the project. Its Ruby copy of a
  ported cop can stay or go.
- Remove a `require:` of the Ruby files once their cops are ported. While a config requires a Ruby
  file that defines a cop, RuboCop runs that cop, whether or not you registered one of its name.
- RuboCop reads the same config. As long as anything still needs it (another custom cop, a plugin
  rbcop does not have), the gem named under `plugins:` must be installed. When nothing does, no
  Ruby starts and the gem can go.

## Limits

- A cop cannot replace one that exists: `register` refuses `Style/Not` and `Rails/Output`.
- Two plugins you register can both add cops to a department that exists already, but not share one
  of their own (`Acme`), nor a cop's name.
- `--plugin rubocop-acme` on the command line hands the run to RuboCop, as for any plugin. Name the
  plugin in the config.
- Every plugin is registered in one call, before the first config loads.
- A cop that panics is reported as a cop error for that file, so do not build with
  `panic = "abort"`.
- An editor or a pre-commit hook must run your binary, not `rbcop`.

## What may change

rbcop is before 1.0 and any minor release may break a cop crate, so pin an exact version.

| Use | Expect |
|---|---|
| `register`, `Plugin`, `Registered`, `cli::main`, `testing` | Small, and meant to stay as they are |
| `Cop`, the methods of `Cx`, `Corrector`, `prelude` | Changes only with a reason, listed in the release notes |
| `ruby_prism` nodes | Change when rbcop moves to another Prism, which follows RuboCop. Use `rbcop::ruby_prism`, not a dependency of your own |
| `helpers`, `directives` and every other hidden module | rbcop's internals: usable, but may change in any release |
