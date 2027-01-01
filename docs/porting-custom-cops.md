# Porting a project's own cops to Rust

A project whose `.rubocop.yml` `require:`s cops of its own runs them in a RuboCop process that rbcop
starts next to itself (README, "Plugins and custom cops"). That process is most of the run. Once the
cops are Rust ([custom-cops.md](custom-cops.md)) and nothing else needs RuboCop, it never starts.

This page is the procedure: a script writes a crate that already gives RuboCop's output, you port one
cop at a time, and a script compares each port with RuboCop. RuboCop stays the reference
throughout, and a cop that cannot be matched stays with it.

## Before you start

- **See what else needs RuboCop.** `rbcop` says on stderr what it runs RuboCop for. A plugin rbcop
  does not have (rubocop-i18n, rubocop-require_tools) keeps the RuboCop process alive after every cop
  here is ported. RuboCop then does less, but still loads the project and parses its files.
- **See which departments the cops are in.** `rbcop::register` refuses a cop in a department of
  RuboCop's own (`Style/Mine`, `Lint/Mine`) or of a plugin rbcop has (`Rails/Mine`). The scaffold
  lists such cops as `blocked`, and RuboCop goes on running them. Moving one to a department of the
  project's own changes its name in the config, in directive comments and in the output, so that is
  the project's decision and not part of a port.
- You need this repository checked out, a Rust toolchain (`rust-version` in `Cargo.toml`), libclang,
  and the RuboCop release rbcop targets, with the plugins the project's config loads.

## 1. Scaffold

```sh
RUBOCOP="bundle exec rubocop" scripts/port-custom-cops/scaffold.sh ~/dev/acme ~/dev/acme/tools/rbcop
```

RuboCop loads the project's config, so the cops found are those RuboCop itself registers. The crate:

| File | What it is |
|---|---|
| `src/main.rs` | registers the plugin `rubocop-<project>`; `PORTED` lists its Rust cops, all commented out |
| `src/<department>_<cop>.rs` | one stub per cop, naming its Ruby source |
| `default.yml` | the cops' default config: enabled, with the options the project sets |
| `rubocop_plugin.rb` | the same plugin for RuboCop: it loads the project's Ruby files, unchanged |
| `overlay/` | the project's config files, with the `require:` entries of those Ruby files replaced by the plugin |
| `cops.txt` | the cops, for `parity.sh` |

The overlay is needed because RuboCop runs every cop of a Ruby file the config requires, whether or
not a port of it is registered. The edited config works for RuboCop too, which loads the Ruby cops
through `rubocop_plugin.rb`. No gem has to be installed for the plugin.

Every cop starts as a stub that RuboCop runs, so the binary is correct from the first build:

```sh
cd ~/dev/acme/tools/rbcop && cargo build --release
RUBOCOP="bundle exec rubocop" ~/dev/rbcop/scripts/port-custom-cops/parity.sh ~/dev/acme target/release/acme-rbcop
```

Set `RBCOP_PATH=~/dev/rbcop` for the scaffold to build against the checkout, not the crates.io
release. A config directory below the project with a `.rubocop.yml` of its own is not read; the
scaffold names those that have a `require:`.

## 2. Port a cop

Write the cop in its stub, uncomment its line in `PORTED`, build, and run `parity.sh` with its name.
[porting-cops.md](porting-cops.md) has how parser's nodes map to Prism's.

## 3. Prove it

```sh
parity.sh <project dir> <built binary> [cop,...]
```

It runs RuboCop with the project's config and the binary with the overlay, each on a copy of the
project with `--only` those cops: in emacs and JSON format, then with `-a` and `-A` on the files with
offenses. Cop errors are compared too. It exits 1 on any difference. `PATHS="app lib"` names what to
inspect when the project does not lint its whole tree; `OUT=<dir>` keeps the reports.

```
Acme/NoSleep        run by binary   offenses     2  differences     0 (json 0, emacs 0, -a 0, -A 0)
Acme/CommentLength  run by binary   offenses     0  differences     0 (json 0, emacs 0, -a 0, -A 0)  not exercised
Acme/NotPorted      run by RuboCop  offenses     1  differences     0 (json 0, emacs 0, -a 0, -A 0)
```

- **`not exercised`**: the cop has no offense in the project, which is usual, since the project is
  linted with it. That is no evidence for the port. Copy the project, add files that break the rule
  in every way the Ruby code tells apart, and run `parity.sh` on the copy with
  `CRATE=<the crate>`. The project's own specs for the cop are a good source.
- **`run by RuboCop`**: equal output says nothing about a port. Either it is not registered, or its Ruby
  file has another cop that is not: RuboCop loads the file for that one and then runs them all. Port
  the rest of the file, or split it. Among cops RuboCop runs, a correction can shift the reported
  columns of later offenses in the same file under `-a`/`-A`; that is rbcop's fallback, not a port.

## 4. Use it

Copy `overlay/` over the project, and have CI, editors and hooks run the built binary instead of
`rbcop`. Keep the Ruby cops and `rubocop_plugin.rb` as long as RuboCop runs anything, and run
`parity.sh` in CI while they are there: it also fails when someone changes a Ruby cop and not its port.

## What does not port mechanically

- **Exceptions.** A Ruby cop that calls a method on `nil`, or a node method its node does not have,
  raises. RuboCop reports `An error occurred while ... cop was inspecting ...`, drops the rest of that
  callback and exits 2. To match, the port has to find those inputs and raise too:
  `std::panic::resume_unwind(Box::new(()))` does so without a panic message.
- **Values computed in Ruby.** A message or limit from the project's own code (a version constant, a
  `YAML.load_file`) has no Rust counterpart. Make it an option in `default.yml` and say in both
  places that they change together.
- **Structural equality.** `==`, `include?`, `uniq` and `Set` on nodes compare trees, not positions.
  `helpers::node_equality::shape` gives a key that does the same.
- **Nodes Prism does not have.** `a.b ||= 1` holds a `send` in parser (`ast::written_call`); a call with
  a block is a `block` around the `send` (`ast::send_range`, `CallNode::block`); several statements are a
  `begin`; a string over several lines is a `dstr` (`ast::is_parser_dstr`).
- **Regular expressions.** The `regex` crate has no lookaround and no backreferences. Rewrite the
  check, or depend on `fancy-regex`.
- **Endless recursion.** Ruby raises `SystemStackError`; Rust ends the process. Give a recursive
  check a depth limit.

Leave a cop to RuboCop when it is `blocked`, when it calls the project's code or a gem at run time,
when it reads other files (the result cache does not know about them), or when a difference remains
that you cannot explain.

## A brief for a coding agent

Replace the four paths and hand this over as it is.

```text
Port the custom RuboCop cops of a Ruby project to Rust cops for rbcop, with output identical to RuboCop's.

Inputs
- PROJECT: <the Ruby project>
- CRATE: <an empty directory for the crate>
- RBCOP: <a checkout of github.com/costajohnt/rbcop at the release to use>
- RUBOCOP: <the command that runs RuboCop in the project, for example "bundle exec rubocop">

Read first, in RBCOP: docs/porting-custom-cops.md, docs/custom-cops.md, docs/porting-cops.md,
examples/custom_cops.rs, src/ast.rs. src/cops/ has 600 ported cops to copy idioms from.

Steps
1. Run: RUBOCOP="$RUBOCOP" $RBCOP/scripts/port-custom-cops/scaffold.sh $PROJECT $CRATE
   Report the cops it lists as `blocked`. They stay with RuboCop: do not rename them.
2. In CRATE run `cargo build --release`, then
   RUBOCOP="$RUBOCOP" $RBCOP/scripts/port-custom-cops/parity.sh $PROJECT target/release/<crate name>
   The untouched skeleton must show 0 differences. If not, stop and report it.
3. For each stub, simplest first:
   a. Read the whole Ruby cop. List every early return, every node type it tells apart, and every
      call that raises on nil or on a node without that method.
   b. Write the port in its stub. One Ruby method, one Rust function, in the same order.
   c. Write probe files: for each item of the list in (a), code that takes that path, and code that
      just misses it. Always include: `&.` calls, calls with a block, `a.b ||= 1`, heredocs,
      strings over several lines, non-ASCII text before the offense, a `# rubocop:disable` comment, and
      the input that makes the Ruby cop raise. Put them in a copy of PROJECT, at a path the cop's
      Include and Exclude let through, never in PROJECT itself.
   d. Uncomment the cop in PORTED, build, and run parity.sh on PROJECT and, with CRATE=$CRATE, on the copy.
   e. Fix the port until both show 0 differences. Never change the Ruby cop, a probe that found a
      difference, or the scripts to get there.
4. Run parity.sh with every cop, on PROJECT and on the copy.

The bar, for each cop you register
- parity.sh exits 0 on PROJECT and on the copy, and its line says `run by binary`.
- The cop is exercised: its offense count on the copy is not 0.
Otherwise comment its line in PORTED again. Correct output from RuboCop is better than a port that
is nearly right.

Leave a cop to RuboCop when it is blocked, calls the project's code or a gem at run time, reads
other files, or still differs after an honest attempt.

Report
- A table: cop, ported or left to RuboCop and why, offenses on PROJECT and on the copy, differences.
- The last lines parity.sh printed, for both runs.
- What still starts RuboCop: the stderr line of `$CRATE/target/release/<crate name>` run in a copy of
  PROJECT with CRATE/overlay copied over it.
- Values taken from the project's Ruby (versions, lists) and where the port keeps them.
```
