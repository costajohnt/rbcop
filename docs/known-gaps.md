# Known gaps and deliberate differences

Tracked so the review phase can close or document each one. "Deliberate" items are intended.

## Security: when rbcop runs Ruby

rbcop itself is a native binary, but in these cases it starts Ruby, and some of them run code from
the project being linted (as RuboCop does, since RuboCop runs that same code):

- **The RuboCop fallback** (#287), on by default when needed: when the config enables cops rbcop
  cannot run (a non-native plugin's, custom cops from a `require:`d file, a cop-less plugin such as
  rubocop-erb), and for `-r`/`--require`, `--plugin` and custom formatter classes. It runs RuboCop
  (`RBCOP_RUBOCOP`, else `bundle exec rubocop`, else `rubocop` on PATH), which loads the project's
  Gemfile, plugins and cop files. Each run prints `rbcop: running <command> for <what>; set
  RBCOP_FALLBACK=0 to skip RuboCop` on stderr first (not under `RBCOP_FALLBACK=1`, which asked for
  it). Under `--lsp`, `--mcp`, the server options, `--editor-mode` or `--stdin` (an editor opening
  a project), given anywhere (command line, `.rubocop`, `RUBOCOP_OPTS`, abbreviated), it runs only
  with `RBCOP_FALLBACK=1`. `--lsp` and `--mcp` then keep one RuboCop running (#919), which has the
  project's Ruby loaded from its start until the server ends: `--mcp` starts it before it reads a
  request, and it never loads a file that a client had this server write (a subdirectory's
  configuration may require one later): it reports that file instead, until the server is restarted. A client's source for a Gemfile, gems.rb
  or gemspec is refused. RuboCop's own server does neither. Turn it off with `RBCOP_FALLBACK=0`: the fallback then starts no Ruby at all,
  and rbcop skips those cops (or refuses those options) with a notice.
- **ERB in config files** (#650): a `.rubocop.yml` (or inherited file) containing `<%` is rendered
  by `ruby -rerb` in that file's directory, which runs the template's code. Only files with ERB tags
  are rendered; `RBCOP_FALLBACK=0` does not stop it. To avoid it, keep ERB out of the config files.
- **Remote `inherit_from` URLs** (#656): fetched by `ruby` running RuboCop's RemoteConfig code
  (src/config/remote_config.rb), which downloads the URL into the cache; no project code is loaded,
  but the project's Ruby (its `.ruby-version` through rbenv and the like) runs. Only configs that
  inherit from a URL do this; to avoid it, inherit from local files.
- **Gem lookups**: `inherit_gem`, and `plugins:`/`require:` of gems, ask `ruby -e` with RubyGems
  where a gem lives. That runs RubyGems, not project code, and only when the config names gems.
- **`AllCops/ProjectIndexIncludesGems`** (#675): with `UseProjectIndex` and this option both set,
  rbcop runs the project's `ruby` with `Bundler.load.specs` to find the bundled gems' sources. That
  evaluates the project's Gemfile, also under `--lsp`, `--mcp` and the server options, as RuboCop
  does. `RBCOP_FALLBACK=0` does not stop it. To avoid it, leave the option off (the default).

**`--no-ruby`** (or `RBCOP_NO_RUBY=1`; rbcop's own option, #771) guarantees none of the above:
rbcop then never starts `ruby`, `rubocop` or `bundle`, in any mode (`--lsp`, `--mcp` and the
server options included). It wins over `RBCOP_FALLBACK` (`=1` too) and `RBCOP_RUBOCOP`. Any
value of the variable except an empty one, `0`, `false`, `no` and `off` turns it on. Case by case:

- The RuboCop fallback is skipped and reported, not an error: the stderr notice ends `--no-ruby
  keeps RuboCop from running them`, and `-f json` adds `skipped_cops` and `skipped_ruby_code`
  ([json-output.md](json-output.md)). The exit status is the run's as usual.
- A `plugins:`/`require:` gem rbcop does not implement (and `rubocop-internal_affairs`) is not
  looked up: a `Warning: rbcop: --no-ruby: finding <gem> (plugins:/require:) needs Ruby, ...` line,
  and its cops count as Ruby code the config requires (skipped as above). A native plugin's
  `plugin_class_name` is not checked, as when its gem is not installed.
- `-r`/`--require`, `--plugin` and custom formatter classes are refused (exit 2), as with no
  RuboCop found.
- ERB in a config file, a remote `inherit_from` URL, `inherit_gem` and
  `AllCops/ProjectIndexIncludesGems` fail the run with exit 2 and `rbcop: --no-ruby: <what> needs
  Ruby, which --no-ruby (or RBCOP_NO_RUBY=1) forbids`.

`--no-ruby` and `--rbcop-version` (rbcop's own version) are not in `-h`, which prints RuboCop's help unchanged. `git` (below) is not Ruby and
still runs for `--changed`.

rbcop also runs `git` for `--changed` and the MCP tools' `changed` scope, as RuboCop does. What
rbcop pins and refuses there (and nothing beyond it):

- Every git call passes `-c core.fsmonitor=false -c core.hooksPath=/dev/null
  -c safe.bareRepository=explicit -c protocol.allow=never -c core.attributesFile=/dev/null`, with
  `GIT_CONFIG_NOSYSTEM=1`, `GIT_ATTR_NOSYSTEM=1`, `GIT_NO_LAZY_FETCH=1`, `GIT_PAGER=cat` and no
  `GIT_EXTERNAL_DIFF`; `git diff` also gets `--no-ext-diff --no-textconv --no-renames`. The file
  lists are the ones RuboCop gets.
- `--mcp` resolves the repository once at startup (`git rev-parse --absolute-git-dir
  --git-common-dir --show-toplevel`) and runs every later git call with `GIT_DIR`,
  `GIT_WORK_TREE` and `GIT_CEILING_DIRECTORIES` (the work tree's parent) set to it, so a repository
  planted later or below the root is never used; with none at startup, `changed` fails as it does
  outside a repository for the whole session. Those calls also read attributes from the empty
  tree (`GIT_ATTR_SOURCE`), so a `.gitattributes` cannot name a filter driver; the cost is that
  `eol`/`text` attributes do not apply when git decides which files changed. This fails closed:
  if git is older than 2.40 (no `GIT_ATTR_SOURCE`) or `git hash-object` gives no well-formed
  empty tree id, `changed` returns an error for the session instead of running git without it.
- The MCP tools refuse to read or write a path whose canonical form is under that git dir or
  common dir, has a `.git`, `.hg`, `.svn` or `.jj` component, or is named `.gitattributes` (any
  case).
- The MCP tools refuse to write configuration rbcop would evaluate on a later call: any `.yml` or
  `.yaml` file (a `.rubocop.yml`, or anything one inherits from, has its ERB rendered by `ruby`)
  and the `.rubocop` options file (`tests/mcp.rs`). Ruby files are written as RuboCop writes
  them.
- Once `rubocop_autocorrection` has written a client's `source_code`, `--mcp` starts no more `ruby`
  until it is restarted: a config not read yet could load that file (ERB with a `require`). What
  still needs Ruby then (ERB, a gem lookup, a remote `inherit_from`) fails the call with `rbcop:
  --mcp: <what> needs Ruby, ...`. Configs already read stay in use. RuboCop has no such limit.
- `rubocop_autocorrection` with `source_code` never writes over a file Bundler evaluates: the
  `BUNDLE_GEMFILE` in use, a `Gemfile*` or `*.gemfile`, `gems.rb` or a `*.gemspec`. Under
  `bundle exec`, the next `ruby` rbcop starts would run what the client wrote. Correcting such a
  file by `path` alone, and a `dry_run`, work as in RuboCop. Ruby files a Gemfile itself loads are
  not recognised.
- `rubocop_autocorrection` with `source_code` and a `path` writes the corrected code only over an
  existing regular file that is Ruby by RuboCop's defaults alone: its extension or exact file name
  is in default.yml's `AllCops: Include`, or it has no extension and a `#!` line. A file with a
  `#!` line, whatever its name, also needs that line's program (after `env`, the first word past
  `NAME=value` assignments and `-S`; any other `env` option refuses) to be exactly one of the
  default `RubyInterpreters`, spelled only with letters, digits and `_./+-` (so nothing `env -S`
  would expand, unquote or unescape). The project's config is not consulted for this, so a
  `RubyInterpreters: []` or an `Include` cannot widen it. Never a new file, and never a file such
  as `.envrc`, `.bundle/config` or a shell `bin/setup` that other tools run or read: the tool
  error is `<path> resolves to <real path>, not an existing file rbcop would inspect as Ruby; not
  written`. Nor may the corrected code add, drop or change a `#!` line (`..., and the corrected
  code changes its #! line; not written`). RuboCop writes any path, creating it if missing.
  Without a `path`, or with `dry_run`, nothing is written and the corrected code comes back as in
  RuboCop (#721).
- `--changed` on the command line (the user's own repository) stays best effort: it is not pinned,
  needs no particular git version and does not read attributes from the empty tree.

Not covered: git still reads the repository's own config (aliases, `core.*`, `diff.*`), the user's
global config and the repository's `info/attributes`; for `--changed` on the command line the
worktree's `.gitattributes` still apply. Those are files the user, not an MCP client, controls.

## Deliberate differences from RuboCop

- A source whose magic comment names `locale`, `external` or `filesystem` is read as UTF-8. Ruby takes
  those from the environment, so RuboCop rejects such a file's non-ASCII text under `LC_ALL=C`.
- A config that names a cop of a newer release than rbcop implements, with that release in the
  lockfile, is accepted ([plugins.md](plugins.md)); RuboCop at the version rbcop implements would call
  it an unrecognized cop.
- The JSON formatter's `metadata` names Ruby 4.0.6 (`ruby_version`, `ruby_patchlevel` 0), the Ruby
  rbcop's RuboCop recordings use (`.ruby-version`): rbcop runs no Ruby to ask. `ruby_platform` is
  the running OS's.
- Layout/ClosingHeredocIndentation's correction is withheld for a terminator that follows a control
  character (NUL, Ctrl-D, Ctrl-Z) on its line, with a target Ruby below 3.3 (#851). RuboCop 1.92.2
  puts the whole line in place of the terminator, so the line keeps its indentation and doubles on
  every pass: `rubocop -A` never ends and its memory grows. The offense is reported as RuboCop
  reports it without `-A`, and stays uncorrected.
- A correction that would make a file larger than 100 times its size plus 1 MiB counts as an
  infinite loop (#851): the file is left as it was, its offenses are reported as not corrected, and
  the run ends with the `Infinite loop detected in ...` error. RuboCop goes on for up to 200 passes,
  which a correction that doubles the file never reaches.
- `-a`/`-A` never save corrections that leave a syntax error. The last pass finds the error; the file
  then stays as it was, its offenses are reported as not corrected, and the run ends with an
  `Autocorrection of ... was not saved` error naming the cops. RuboCop writes the broken file. The
  parity tests and gates set `RBCOP_TEST_KEEP_BROKEN` to compare those files too.
- Nor do they save corrections that move an `ascii-8bit` or `binary` magic comment off the line it
  counts on (Style/Copyright puts a notice above it) in a source with bytes that are not UTF-8: the
  error says that it would change the source's encoding (#1005). RuboCop writes the file and then
  reports an `Invalid byte sequence in utf-8.` in it.
- A source with such a magic comment that holds a character from U+F780 to U+F7FF is inspected but
  not corrected, and the formatters show the character as U+FFFD: rbcop uses these private-use
  characters for the bytes that are not UTF-8.
- `-f json`, `sarif`, `rdjson` and `html` report a source with such a magic comment like any other, with
  U+FFFD for each byte that is not UTF-8, and the run ends with its normal exit status (#1013). RuboCop's
  formatters (reviewdog's, for rdjson) raise at the end of the run, which exits 2 without that report:
  json (`"\xE3" from ASCII-8BIT to UTF-8`) when a message, a correction or the reason of a suppressed
  offense holds such a byte, sarif for a message or a reason, rdjson for a message or a correction, html
  (`incompatible character encodings: UTF-8 and BINARY (ASCII-8BIT)`) when a quoted line has any
  character past ASCII, be it valid UTF-8 (`'café'`). One such file would cost the report of every other
  file. The text formatters print the bytes as they are, as RuboCop's do. Cases:
  tests/formatters/expected, with RuboCop's output in tests/formatters/rubocop-output.
- Style/TrailingBodyOnClass, TrailingBodyOnModule and TrailingBodyOnMethodDefinition move a body in
  parentheses (`class A; (a)`) whole. RuboCop reports the same offense but breaks the line inside the
  parentheses: the offense is found again on every pass, or (`def a; (b; c)`) the file no longer parses.
- `-o/--out` pointing at a file being inspected is refused (RuboCop truncates the file).
- `-o/--out` (or anything that could become it) in a `.rubocop` arguments file is refused.
- `-a`/`-A` never write a file (or make it executable, Lint/ScriptPermission) whose canonical path (symlinks resolved) is outside the canonical
  working directory, a directory given as an argument, or a file given as an argument. RuboCop
  follows symlinked files and directories found while walking and rewrites their targets. Such a
  file is still inspected and reported as without `-a` (no `[Corrected]`), left unchanged, and
  `rbcop: not autocorrecting <file>: it resolves to <path>, outside the project` goes to stderr;
  the exit status follows its offenses. The check is repeated right before the write, which follows
  no symlink after it (directories are opened one by one, relative to the last). `--stdin` is unaffected.
  The RuboCop fallback corrects only the files inside too: the others go to a RuboCop without `-a`. A
  run handed to RuboCop as a whole (`-r`, `--plugin`, a custom formatter class) follows RuboCop's rule.
- `--diff` changes no file mode: Lint/ScriptPermission's correction makes the file executable under
  RuboCop's `-a --diff`.
- The result cache keeps a run's offenses with their corrections (RuboCop 1.92.2's
  Offense#corrections, printed by the JSON formatter) only when a JSON formatter is in use, and
  those entries live apart from the others: switching between `-f json` and another formatter is a
  cold run, and MaxFilesInCache counts both sets. RuboCop keeps one entry per file with the
  corrections always (recording them on every run cost a warm rails run about 40% more CPU).
  Output is the same either way.
- Offenses rbcop reports without applying a fix it withholds on purpose (the rubocop-rails,
  rubocop-rspec, rubocop-factory_bot, rubocop-capybara and rubocop-discourse corrections below that would splice
  content that is not inert) carry no `correction` in the JSON formatter's output, where
  RuboCop's carry the edits it would make. The offense, its message and `correctable` are the same.
- A bare `+` cop name in a `rubocop:push` or `rubocop:next` directive that two departments share
  is kept as written, so it opts in no cop. RuboCop 1.92.2 raises AmbiguousCopName for it from
  CommentConfig#opt_in_cops (`expand_cop_name`).
- `--diff` with `RBCOP_FALLBACK=1` is refused when the RuboCop child would run (it corrects by writing);
  without it, `--diff` skips the fallback and prints the not-running notice.
- HTML formatter escapes `& < >` in messages outside code spans and fully escapes paths; GitHub
  Actions formatter escapes CR/LF in the `file=` property. Output differs only when those appear.
- JUnit escapes cop names in attributes (no effect for real cop names).
- Style/RedundantFormat evaluates `format` at lint time; a width, precision or result over 10,000
  bytes (`format('%999999999d', 1)`) gets no offense instead of building a huge string
  (`MAX_FORMAT_OUTPUT` in `src/cops/style/redundant_format.rs`).
- Discourse/Plugins/CallRequiresPlugin on a controller whose parent class is looked up as a file already
  being checked is a cop error on that file: rbcop prints `An error occurred while ...`, inspects the
  other files and exits 1. RuboCop recurses until SystemStackError, which it does not rescue: its run
  ends there (exit 1, a backtrace that does not name the file) and reports nothing for the files
  after that one. The cop looks for the parent's file from the controller's own directory up, so the
  file itself is enough (`Admin::UsersController < UsersController` in
  `app/controllers/admin/users_controller.rb`, whether or not `app/controllers/users_controller.rb`
  exists), as are two files that name each other, or a controller whose parent is such a file. Left
  as it is: an abort cannot be matched without stopping the run on a file RuboCop cannot lint at all.
  mastodon has one such file; its recording leaves the cop out there (`config/oracle-aborts.tsv`).
- A file whose AST is nested more than 1,000 levels deep (`runner::MAX_AST_DEPTH`; the deepest
  corpus file is 46) is not inspected: rbcop prints `rbcop: <file>: nested more than 1000 levels
  deep, not inspected.` and counts it as an error (exit 1). RuboCop dies with SystemStackError on
  such files (10k nested arrays); many cops and helpers recurse over the tree. Prism itself rejects
  10k nested expressions, but left-associative chains (`a.b.b...`, `a + a + ...`) have no limit.
  `AllCops/UseProjectIndex` leaves a file nested more than 10,000 levels deep out of the index (`MAX_DEPTH`
  in `vendor/rubydex/src/indexing.rs`); the rubydex gem crashes Ruby on it.
- Regexps nested more than 1,000 groups or character sets deep are treated as unparsable by
  `helpers::regexp_parser` (the regexp_parser gem parses them), so cops that use it report nothing
  for that regexp. Only interpolated regexps get there: Prism rejects deeper plain literals.
- Lint/LiteralInInterpolation reports no offense for an integer literal over 1,000 32-bit words
  (about 9,600 decimal digits): converting it to decimal is quadratic (`"#{0xfff...}"` with 200k
  hex digits took 2.6 s).
- A config integer beyond 64 bits (`Max: 99999999999999999999`, or a base-60 sum) loads as
  `i64::MAX` (or `i64::MIN`); Psych makes a Bignum. Cops behave the same (nothing reaches that size), but
  `--show-cops` and messages that quote the limit (`[14/-99999999999999999999]`) print the
  saturated value where RuboCop prints the digits as written.
- Config regexps the regex crate rejects (lookaround, backreferences, atomic groups) run on
  fancy-regex (`config::value::RubyRegex`), which has no match cache: a search is capped at 1M
  backtracking steps, then retried one start position at a time with 10k steps each, within a
  budget of 64 retried positions per call; a start position that exhausts its steps, and
  every position past the budget, counts as no match. The steps spent giving up are also summed
  per pattern and file (32 call budgets, about 2 s): past that the pattern answers no match in that file
  without searching, even where a search would have been cheap. Onigmo finishes such patterns
  (`(a|aa)+(?=c)` on a long run of `a`) and may find a match at a position rbcop gave up on.
- `-a/-A` writes a corrected file through a temporary file in the same directory renamed over it
  (`autocorrect::write_source`), so a crash or a full disk never leaves it truncated; RuboCop
  truncates and writes in place. The file is synced, and each directory written in is synced once at
  the end of the run. Mode, group, symlinks (the target is written) and hard links (written in place,
  the new content over the old before the file is cut to its length) are kept, as are files owned by
  another user or in an unwritable directory (in place);
  extended attributes and ACLs are not copied to the renamed file. Files are written in the reporting
  loop, in target order, so an error or `--fail-fast` stops before later files change.
- `-a/-A` inspects and corrects files in parallel before writing them, so the time between reading a
  file and writing it is the run, not one file's inspection as in RuboCop. A file that no longer
  holds what was read (an editor or another tool changed it meanwhile) is not written:
  `rbcop: not autocorrecting <file>: it changed on disk after it was read` goes to stderr and the
  file is inspected again and reported as without `-a` (no `[Corrected]`). It is checked again right
  before the write; a file found changed only then is left alone with the same warning but still
  reported as corrected. RuboCop overwrites such a file.
- Directory walks follow symlinked directories and keep symlinked files, as TargetFinder does, so
  `-a/-A` corrects files a project links to outside itself, exactly as RuboCop does (checked on a
  scratch project). A symlinked directory that is already an ancestor of the walked directory
  (same device and inode) is not entered: RuboCop's realpath prefix test misses two-link cycles
  (`d1/to2 -> ../d2`, `d2/to1 -> ../d1`) and lists the same files under ever longer paths until the
  OS returns ELOOP. The walk is iterative.
- An `inherit_from` cycle is an error (`... inherit_from cycle through ...`, exit 2); RuboCop recurses
  until SystemStackError.
- A panic outside a cop (cop panics are reported as cop errors) ends the run at that file with
  `rbcop: internal error while inspecting <file>` (exit 2).
- Cop errors (every kind rbcop reproduces: config values, AmbiguousCopName directives, the
  InflectorPath file, crashes) print only the `An error occurred while <Cop> cop was inspecting
  <location>.` line. RuboCop's Team#handle_error follows it with `To see the complete backtrace run
  rubocop -d.` (the backtrace under `-d`, which rbcop does not have). After the `N error(s)
  occurred:` list at the end of the run rbcop prints its own text,
  `Errors are usually caused by rbcop bugs.`, `Please report a bug with the file and configuration
  that triggered it.`, `Mention the following information in the issue report:`, `rbcop <version>`,
  where RuboCop prints `Errors are usually caused by RuboCop bugs.`, `Please, update to the latest
  RuboCop version if not already in use, and report a bug if the issue still occurs on this
  version.`, its issues URL, a blank line, `Mention the following information in the issue report:`
  and its `-V` line: bugs in rbcop's output belong to rbcop.
- Error wording for I/O failures follows Ruby's (`Permission denied @ rb_sysopen - <file>`,
  `... @ rb_sys_fail_on_write - <out file>`) but without the backtrace; a failed `-o` directory or
  file creation is worded `<path>: <reason>`. Formatter output is written unbuffered, so a write
  that fails (a full disk) stops the run at the first file reported after it; Ruby buffers an `-o`
  file and raises only when the buffer is flushed (at the end of a short run, as
  `... @ fptr_finalize_flush - <out file>`).
- rubocop-rails corrections that splice string or symbol content from the file into new source are
  withheld when that content is not inert. RuboCop applies them unescaped and can write arbitrary
  code (`tag("div\nsystem('x')")` becomes `tag.div` and then `system('x')()`). Offenses and
  `[Correctable]` markers are unchanged. Under `-a`/`-A` such an offense stays `[Correctable]`
  (not `[Corrected]`) and the source is left as is. Corrections are applied only when:
  Rails/ContentTag: the tag name matches `\A[a-z_][a-zA-Z0-9_]*[!?]?\z`.
  Rails/DotSeparatedKeys: every key and scope part has no quote, backslash, `#{` or line break.
  Rails/LinkToBlank: an existing `rel:` is a plain `'...'`/`"..."` literal whose source equals its
  value with none of those characters, and a new `rel:` copies a `'`, `"` or `:` delimiter.
  Rails/RootPublicPath: the path after `public/` has none of those characters.
  Rails/MigrationClassName: the file name camelizes to `\A[A-Z][A-Za-z0-9_]*\z`.
  Rails/FilePath: path segments joined into one `"..."` (or split into `, "..."` arguments) and an
  extension moved into a literal are inert in that literal: no matching quote (the other quote is
  fine), backslash, `#{`/`#@`/`#$` (for `"..."`) or line break; source moved out of a
  `"#{Rails.root}/..."` string into a new `"..."` is corrected when that string is a plain `"..."`
  literal, or (a `%{...}` literal, a heredoc) when the moved text has no `"`, backslash or line break. `File.join` segments are re-escaped (`inspect`) and stay corrected.
  Rails/EnvironmentComparison: the compared value is an identifier (it becomes `Rails.env.<value>?`).
  Rails/RakeEnvironment: a symbol task name is a plain label (`\A[A-Za-z_][A-Za-z0-9_]*\z`).
  Rails/I18nLazyLookup: the key that goes into the new `'...'` has none of those characters.
  Rails/StrongParametersExpect: a string or symbol `require` key that becomes a `key:` label is an
  identifier.
  Rails/RootPathnameMethods: a `Dir.glob(Rails.root.join(...))` pattern joined from literal
  arguments is inert in its new quotes, by the same rule as Rails/FilePath.
  Other Rails corrections insert source text or escaped literals (`inspect`/`dump`) and are not
  changed. Fixture: tests/autocorrect/rails_untrusted_text (RuboCop's output is kept in
  `rubocop-output/`).
- Rails/RedundantActiveRecordAllMethod reports an `all` that is an argument of a querying method
  whose receiver is also `.all` (`Foo.all.merge(Bar.all)`), as RuboCop does, but withholds that
  correction: RuboCop removes the argument's `all` and the parent's dot and writes
  `Foo.merge(Bar.)` (a syntax error), or `where()` for `all.where(all)`. The receiver's `all` is
  corrected as usual; once it is, the argument is no longer reported (its parent's receiver is not
  `.all` any more), so under `-a`/`-A` rbcop reports only offenses that remain. Fixture:
  tests/autocorrect/rails_all_argument (RuboCop's output in `rubocop-output/`).
- Style/Not keeps a match with a regexp literal on the left in parentheses: `not /a/ =~ x` becomes
  `!(/a/ =~ x)`. RuboCop writes `!/a/ =~ x`, which negates the regexp instead of the match (it adds
  parentheses only for a `send`, and parser has `match_with_lvasgn` there). Offenses are the same.
  Lint/AmbiguousRegexpLiteral puts parentheses around the match as well, so with both cops correcting
  the pair is doubled: `!((/a/ =~ x))`, where RuboCop has `!(/a/ =~ x)`.
  Fixtures: tests/autocorrect/not_regexp_match and ambiguous_regexp_not (RuboCop's output in
  `rubocop-output/`).
- Lint/AmbiguousRegexpLiteral puts parentheses around the match in `not /#{a}/ =~ x` too. RuboCop does
  that only for a regexp without interpolation; here it adds `()` after `x`, so `x` becomes a method call
  and Lint/UnusedMethodArgument can rename the parameter. Offenses of the cop are the same.
  Fixture: tests/autocorrect/ambiguous_regexp_not_interpolated (RuboCop's output in `rubocop-output/`).
- rubocop-minitest corrections were checked against the same rule: none splices string or symbol
  content into new source (they move the source of whole arguments and receivers, and write method
  names and operators, which are identifiers), so none is withheld.
- rubocop-rspec, rubocop-factory_bot, rubocop-capybara and rubocop-discourse corrections that splice string or symbol
  content into new source are withheld by the same rule (offenses and `[Correctable]` unchanged).
  Corrections are applied only when:
  RSpec/ExcessiveDocstringSpacing, and RSpec/ExampleWording on a `'a' \ 'b'` concatenation: the
  docstring text written back between its delimiters has no backslash, none of the delimiter's
  characters and (when it interpolates) no `#{`/`#@`/`#$`; a concatenation is made of plain quoted
  literals with one quote; no heredoc is opened on its lines. (Since rubocop-rspec 3.12.0
  RSpec/ExcessiveDocstringSpacing itself corrects only a docstring whose source is its value, so
  escapes, percent literals and concatenations are reported without `[Correctable]` in both.)
  RSpec/ExampleWording on one literal: the rewritten literal still parses as one string with the
  same delimiters and the same interpolated code (rubocop-rspec 3.11.0 edits the literal's source),
  and where a heredoc is opened on its lines neither it nor the original has a line break (the
  heredoc keeps its body).
  RSpec/ExpectChange (block style): the attribute is a method name.
  RSpec/MetadataStyle (hash style): the symbol is a plain label.
  RSpec/ReceiveMessages: every merged key is a plain label (otherwise the whole group is withheld).
  RSpec/MatchWithSimpleRegex and RSpec/SharedExamples: the literal they write (escaped since
  rubocop-rspec 3.11.0) parses as one string and is not a heredoc's, and where a heredoc is opened on
  its lines neither it nor the code it replaces has a line break.
  FactoryBot/AssociationStyle (implicit style): the association name, keys and factory names are
  plain names.
  FactoryBot/CreateList (block form): the factory name is a plain name.
  Discourse/FabricatorShorthand (different names): both are plain names.
  Capybara/RSpec/CurrentPathExpectation and Capybara/RSpec/CurrentUrlExpectation: a string turned
  into a regexp literal (`Regexp.new(text).inspect`) is printable ASCII or tabs, and rbcop's regexp
  checks (Prism, `helpers::regexp_parser`, `helpers::onigmo_compile`) model all of it. Text they
  reject is left uncorrected, as RuboCop leaves a string that is not a valid regexp; other text
  (non-ASCII characters, `\p{...}` names and the other constructs `onigmo_compile` does not model)
  is withheld. A backtick string (CurrentPathExpectation) has no backslash, backtick or `#`.
  Capybara/SpecificFinders and Capybara/RedundantWithinFind withhold nothing: since
  rubocop-capybara 3.1.0 they write escaped `'...'` literals and argument source.
  Fixture: tests/autocorrect/rspec_untrusted_text (RuboCop's output in `rubocop-output/`).
- The result cache (`src/cli/cache.rs`, #281) follows RuboCop's `AllCops: UseCache`, `--cache`,
  root lookup (`RUBOCOP_CACHE_ROOT`, then `--cache-root`, then `AllCops: CacheRootDirectory`, then
  `$XDG_CACHE_HOME/<uid>`, then `~/.cache`), symlink refusal, `MaxFilesInCache` pruning and its
  warnings, with these differences:
  - Entries live in `<root>/rbcop_cache`, in rbcop's own format, so the two tools never read or
    prune each other's entries. With the RuboCop fallback a file has two entries, one for its
    offenses; `MaxFilesInCache` counts them as one.
  - The key also covers what RuboCop's leaves out: the target Ruby version (from `.ruby-version`,
    `Gemfile.lock`, ...), the locked gem versions, the plugins loaded and the cop registry a file
    sees. Where RuboCop serves a stale result after such a change, rbcop inspects the file again.
    The existence of the file `RSpec/SpecFilePathFormat: InflectorPath` names is not in the key.
  - With `-a`/`-A`, only files without offenses are saved (RuboCop saves every inspected file,
    corrected offenses marked uncorrected, at offsets of the source before correction). A cached
    file without offenses is skipped and one with offenses is inspected again, as in RuboCop.
  - Pruning removes directories it emptied up to `rbcop_cache`, not above it.
  - Reading an entry sets its mtime to now, so pruning removes the least recently used entries.
    RuboCop's never change once written: the entries every run reads are the oldest and go first,
    while outdated entries of edited files stay (#778).
  - Pruning keeps going past an entry it cannot remove; RuboCop 1.92.2 stops at the first removal
    error and prints it under `-d`.
  - Where RuboCop raises (no home directory, a cache directory that cannot be created for a
    reason other than EACCES/EROFS, an entry that cannot be written), rbcop runs without saving.
- `--report-unused-todo-entries` audits only the `.rubocop_todo.yml` entries of cops rbcop
  implements: for any other cop it cannot tell whether the file is still flagged, so the entry is
  not listed (RuboCop lists it when its cop no longer flags the file).
- `--regenerate-todo` takes from the command recorded in `.rubocop_todo.yml` (a file the project
  controls) only the options `--auto-gen-config` itself records there (`--auto-gen-config`,
  `--[no-]auto-gen-only-exclude`, `--disable-pending-cops`, `--enable-pending-cops`,
  `--[no-]preview`, `--exclude-limit N`, `--no-exclude-limit`, `--[no-]offense-counts`,
  `--[no-]auto-gen-timestamp`, `--[no-]auto-gen-enforced-style`); anything else there (an output
  file, a config, paths, `--regenerate-todo`) is dropped with a warning. RuboCop parses the whole
  recorded command. A `--regenerate-todo` is expanded once.
- `--auto-gen-config` writes `.rubocop_todo.yml` and the config it adds the inheritance to as `-a`
  writes files: only inside the project (the working directory and the command-line paths), and
  never through a symlink (`rbcop: not writing PATH: ...`, exit 2).
- `--auto-gen-config` keeps ExcludeLimit values (`Max`, `MinDigits`) in memory. RuboCop writes them
  under its cache root (`auto-gen-tmp/`, left behind empty), where concurrent RuboCop runs sharing
  that root mix their values; with two such parameters for one cop (Metrics/ParameterLists'
  `Max` and `MaxOptionalParameters`) rbcop writes them in the order they were first set, RuboCop
  in the directory listing order of those files.
- `--lsp` (#292) answers as RuboCop's language server does, message for message (tests/lsp,
  recorded with `scripts/lsp.sh`), except: an offense whose correction rbcop withholds (above) is
  published with `correctable: false`, the not-autocorrectable note and no Autocorrect quick fix,
  where RuboCop offers its edit. The server's stderr log carries the same lines, but an error while
  handling a request is logged as `[server] Error <message>` without RuboCop's exception class for
  rbcop's own errors and without the backtrace line; as in RuboCop such a request gets no response.
  Plugin and custom cops rbcop does not implement run only with `RBCOP_FALLBACK=1` (above). If that
  RuboCop cannot start or ends, stderr says so once and the server goes on with rbcop's own cops; it
  is started again after the next save.
- `--mcp` (#293) answers as RuboCop's MCP server does on the `mcp` gem 0.25.0, line for line
  (tests/mcp, recorded with `scripts/mcp.sh`): the same `rubocop_inspection`,
  `rubocop_autocorrection` and `rubocop_explain` tools, schemas, results and JSON-RPC errors.
  RuboCop serves only with that gem installed, and otherwise prints
  ``Error: Unable to load `mcp` gem. ...``; rbcop has no gem dependency and always serves. Newer
  `mcp` gems (1.x) may answer the protocol methods differently; the tool results are RuboCop's own.
  Except: RuboCop's tools read and write any path the client names, while rbcop's refuse one that
  resolves outside the working directory (an absolute path, `..`, or a symlink pointing out,
  including one met while walking a directory) with the tool error `<path> resolves to <real
  path>, outside the project`, and write as `-a` does (never through a symlink, never a new
  file); `rubocop_explain` refuses such a `path` too rather than read the configuration that
  applies there. An MCP client may be a model following text from the code it reads.
- `--explain` prints the sections of a cop's documentation comment from src/cop_docs.txt
  (scripts/dump-cop-docs.rb, RuboCop's and the native plugins' cops), since rbcop has no Ruby
  sources to read. A cop of a plugin rbcop does not implement, or of a `require:`d local file, is
  explained without those sections (description, properties, configuration and references only).

## Open gaps

- Lint/ShadowedException and `Timeout::*` / `Resolv::*` (#814): RuboCop resolves a rescued
  constant with `Kernel.const_get`, and those classes exist only once some code required `resolv`
  (and with it `timeout`). In a RuboCop run that is Style/IpAddresses' file, which the lazy cop
  registry loads only when the cop is mobilized: not excluded by `--except`, kept by `--only`, and
  enabled (or named exactly in `--only`). Once loaded it stays loaded for the rest of the process.
  rbcop resolves them for a file exactly when Style/IpAddresses is mobilized for that file's
  config. It cannot follow what earlier files did, since RuboCop's answer depends on which files
  it inspected before (RuboCop 1.92.2, `m.rb` holding `rescue RuntimeError, ::Timeout::Error`,
  a config that leaves Style/IpAddresses disabled):
  - `rubocop a.rb m.rb`, where `a.rb` has `# rubocop:disable Style/IpAddresses` (or
    `# rubocop:disable Style`): the directive's cop lookup loads the cop, so `m.rb` gets the
    offense. `rubocop m.rb z.rb` with the same directive in `z.rb` does not.
  - A nested `.rubocop.yml` enabling Style/IpAddresses in `s/`: `rubocop s/m.rb m.rb` reports both
    files, `rubocop m.rb s/m.rb` only `s/m.rb`.
  - A remote `inherit_from` URL loads `net/http` (and so `timeout`) only when its cached copy is
    older than a day and RuboCop downloads it again; rbcop does not model that either.
  rbcop's table (scripts/dump-ruby-exceptions.rb) is a default-config run's classes plus the ones
  `require 'resolv'` adds, flagged as such.
- An `else` without `rescue` in a def, class, module or (from 2.5) do/end block body below 2.6:
  rbcop lints the file as the parser gem does (Lint/UselessElseWithoutRescue), but Prism's tree
  has the `else` statements as plain body statements where the parser gem wraps them in a `begin`
  (`(begin (int 1) (begin (int 2)))`), so cops judging the body's last expression can differ
  (Naming/PredicateMethod and Style/ReturnNilInPredicateMethodDefinition on a `def foo?` whose
  `else` returns `nil`); likewise Lint/Void misses `1` in `begin; 1; else; 2; end` (#608).
- `0.. ..3` at TargetRubyVersion 2.6 (the parser gem's `(0..)..3`): rbcop accepts it, but cops see
  Prism's `0..(..3)`; only Layout/SpaceInsideRangeLiteral skips the inner beginless range (#609).
- `--lsp` and `--mcp` run only the cops rbcop implements unless `RBCOP_FALLBACK=1` (above), and
  print no skipped-cops notice. `--mcp` reads a file that is not UTF-8 lossily, and an I/O error other
  than the ones RuboCop turns into a tool error is reported in Errno's words but not always with
  Ruby's exact message; `Kernel#Integer` cursors such as `0x1` are refused. A buffer with
  an encoding magic comment is inspected as UTF-8 text, as RuboCop inspects it, but a corrected one
  is reread through the magic comment as `-a` rereads files. A request the reader cannot parse
  ends the server with status 2, as in RuboCop, with rbcop's wording of the error.
- standard's directive comments (docs/plugins.md) are honoured once a `require:` loads a gem's
  `standard/rubocop/ext.rb`, without checking the gem's dependencies: RuboCop 1.92.2 refuses the
  released standard 1.57.0 (it requires `rubocop ~> 1.91.0`) with `Unable to activate
  standard-1.57.0, because rubocop-1.92.2 conflicts with rubocop (~> 1.91.0)`, where rbcop runs
  and honours its `# standard:` comments. A local `require: ./file.rb` that loads ext.rb is not
  followed, so its comments stay plain comments.
- standard-performance and standard-rails (docs/plugins.md, "The standard family") run the cops
  of the rubocop-performance and rubocop-rails versions rbcop implements (1.27.0, 2.38.0), not of
  the older ones their gemspecs require (`~> 1.26.0`, `~> 2.34.0`) and the project's lockfile
  therefore has. Where a cop changed between the two, rbcop reports what the newer one reports.
  rbcop does not check that the upstream gem is installed: RuboCop fails to load standard-performance
  without it. A Performance or Rails cop the config names that rbcop does not know gets RuboCop's
  unrecognized-cop error and not the newer-lockfile warning.
- Static regexp literals Onigmo rejects (RuboCop compiles each with `Regexp.new` and reports
  Lint/Syntax): `helpers::onigmo_compile` ports the checks of re.c and Onigmo (Ruby 4.0.6). A
  pattern nested more than 500 levels deep, or whose group calls (`\g<..>`) take more than 200,000
  steps to follow, is not checked. In a binary source a message that quotes an escaped non-ASCII
  character (`/\é(/`) has U+FFFD where RuboCop writes the bytes.
- Escapes the parser gem rejects below 3.3 are checked as its lexer does (`legacy_escapes`). Not
  reproduced: a character literal whose escape the gem ends earlier or later than Prism
  (`?\M-é`, `?\c\c\ca`), an escape that takes the literal's closing delimiter in one of the two only
  (`"\c\c"`), and `?D800`, which the gem reads as `?D` and `800`.
- A `\` line continuation at the end of a heredoc's opening line below 3.3 (`x = <<~E.strip \`):
  the parser gem's lexer starts the heredoc body on the next line and also resumes the code there,
  so the body's first line is lexed twice, as body and as code (`x = <<~E.strip \` + `  a` + `E`
  is `x = "a\n".strip(a)` followed by a statement `E`; other shapes fail with `unexpected token`).
  rbcop parses the file as Prism (and Ruby) do, body as written and the code joined after the
  terminator, so the AST and offenses are RuboCop's at 3.3. No offset-keeping rewrite of the
  source can give Prism a tree where one line is both a string's content and code (#581).

- Target Ruby below 3.3 (RuboCop parses with the parser gem's grammar for the target):
  `src/legacy_syntax.rs` reports the parser gem's Lint/Syntax for syntax newer than the target and
  for genuine syntax errors, approximating racc's error recovery for the diagnostics after the first
  (module doc). Below 2.7 the runner drops Prism's NumberedParametersNodes, so `foo { _1 }` is a
  block without arguments for every cop (`_1` reads stay LocalVariableReadNodes:
  `node_types::is_legacy_numbered_read` for cops that tell variables from sends). Oracles with
  `config/all-cops.yml` + TargetRubyVersion, diff lines left (specs: all low targets;
  rails/discourse: 2.7 and 3.1): specs 2.5 7, 2.7 1, 3.0 1, 3.1 1, 3.2 1; rails 2.7 0, 3.1 0;
  discourse 2.7 32 (11 of 12609 files), 3.1 1. What remains:
  - The first error's wording, token name or position on invalid code, when both tools reject the
    file: rbcop parses with Prism and maps its errors onto the parser gem's racc messages, but the
    two lexers and grammars can fail at different places on arbitrary broken input (`%z(a)`, a
    stray `:` or `?` before a name, a blank line before the `)` of `foo (a`: the parser gem's second
    tNL, which Prism has no token for). Of 2,500 files of real code with one token changed, 3% had
    another first error (3.2 and 2.7). Both tools report the file as unparseable and run no other
    cop on it, so the outcome is the same; only the Lint/Syntax message text or column differs.
    Differences in WHETHER code parses (rbcop accepting what the parser gem rejects, or the
    reverse) are bugs, not part of this gap.
  - One form Ruby itself rejects, as Prism does, but the parser gem accepts, so rbcop alone reports
    Lint/Syntax: a pattern key interpolating only a string, `in "#{ "a" }":` (#881). For the others
    (`in - 1`, `a&. &.b`, `def (1.5).foo`, `return a: 1`) cops see the parser gem's code, but a sign
    and its number in a pattern are one token (Layout/ExtraSpacing misses `-  1`).
  - Follow-up diagnostics after the first error in a file: recovery is modelled (including the
    lexer's cmdarg stack and in_kwarg flag left set by abandoned constructs, and racc's C core
    popping one state too many after a semantic action's yyerror), not the LALR tables, so some
    cascades still differ: whether racc gives up after an error at the top level (it does not when
    the failing token follows a bare name, as in `a ^ B c`, but does in other bare-name cases),
    `case/in` and `when` bodies after recovery, an `else` left by a popped `if` in a block, and
    template junk in the specs corpus at 2.5 (`def %{x}`, `case ... in` below 2.7).
  - Below 2.3 nothing lexer-level is checked (`&.`, `<<~`, `"a": 1`, `1r`, required keyword
    arguments are accepted); no oracle below 2.5 was recorded.
  - A `{` that opens a hash whose contents are invalid (`x == { |i| i }`, `{{#if x ~}}` where `#`
    starts a comment) gets its first error at the `{` instead of the token after it.
  - Up to 2.5, the parser gem's tree for an `else` without `rescue` (the else statements in a `begin`
    of their own) is Prism's statements with the `else` blanked out (`runner::useless_elses`);
    Naming/PredicateMethod and Style/ReturnNilInPredicateMethodDefinition take that `begin` as the
    method's value (`Source::after_lonely_else`), other cops see the flat statements. An empty one
    ends the run, as in RuboCop (`undefined method 'type' for nil`).
  - One syntax-error file of the chef corpus (target 2.7) has such a difference (the `{{` template
    above): it is in `scripts/check-skip.txt`, which check-cops.sh leaves out, and in
    `scripts/autocorrect-skip.txt`.
  - After recovery resumes, the rest of the file is parsed again, and where that parse reads other
    tokens than the whole-file one the walk goes on over its tokens (#753). Not when recovery
    resumes inside a `#{...}`, or with a heredoc left open further on: there the whole file's
    tokens are used, and the follow-ups can differ.
- rbcop is compared with RuboCop 1.93.0 on Prism 2.3.0, which a fresh install resolves. On Prism 1.x
  RuboCop differs at targets from 3.3: it accepts `x = foo 1 or c`, words some `Lint/Syntax` messages
  differently and places an invalid regexp's error on the whole literal. A bundle with rubocop-sorbet
  is such a case: its rbi dependency does not accept Prism 2 yet (`scripts/allow-prism-2.sh`).
- `Sorbet/EnforceSignatures` converts signatures with spoom, which fails on Prism 2
  (`undefined method 'attach_comments!'`), so RuboCop drops those offenses there. rbcop keeps them:
  `expected/` of `tests/autocorrect/sorbet_signatures_to_sig`, `sorbet_signatures_to_rbs` and
  `sorbet_rbs_optional_arguments` was recorded on Prism 1.9.0, `rubocop-output/` on 2.3.0. Record
  `expected/` again once spoom supports Prism 2.
- Below 3.0, a command call with a `do` block as the body of an endless method
  (`def a(x) = puts x do`) is a syntax error either way, but Prism 2.x rejects the `do` too and gives
  another tree after it, so a follow-up error can be missing or another one
  (`tests/prism_followups.rs`).
- From target 3.4, RuboCop on Prism 2.3 fails on a file that passes the implicit block parameter by
  name alone (`foo { bar(it:) }`): ``Undefined method 'name' for an instance of
  prism::itlocalvariablereadnode``, with no other offense for the file. The code is valid, so rbcop
  inspects the file (`tests/prism_followups.rs`).
- `-d/--debug` (#297, tests/debug.rs) prints RuboCop's lines: each config file as it loads
  (`For <dir>: `, `configuration from`, `Inheriting `, `AllCops/Exclude `, `Plugin `, `Ignoring
  AllCops/Exclude from parent folders`), a setting an inherited file's overrides, `Use parallel by
  default.`, `Running parallel inspection` / `Skipping parallel inspection: ...`, `Scanning <file>`,
  `Loading cache from <entry>`, the result cache pruning and `Finished in N seconds`; it shows cop
  names and skips the extension suggestions, as RuboCop does. Differences:
  - default.yml files rbcop has built in are named `<rbcop built-in>/rubocop/config/default.yml`
    and `<rbcop built-in>/<plugin gem>/config/default.yml` (RuboCop names the installed gem's file).
  - Cache entries and the pruned directory are rbcop's own (`rbcop_cache`, see the result cache
    above).
  - In parallel inspection (RuboCop's default when only output options are given) RuboCop's worker
    processes print the configs they load and the cache entries they read in an order that depends
    on scheduling and output buffering, and a directory's config once per worker that loads it.
    rbcop prints them in file order, each config once, after `Running parallel inspection` and
    before the `Scanning` lines (the order RuboCop's output has when there are no more files than
    workers). Serial inspection (`--cache`, `--no-parallel`, `-F`, ...) matches line for line.
  - Cop errors and warnings get no Ruby backtrace (rbcop has none), so `-d` does not change them.
  - A `-V` under `-d` names the config file it reads, as RuboCop does; RuboCop's `-V` lists the
    loaded plugins' versions, which rbcop's does not.
- `--profile` and `--memory` (#297): RuboCop's are StackProf's CPU profile and MemoryProfiler's
  allocation report of the Ruby VM (and without those gems installed it stops with `You don't have
  stackprof installed...`, exit 2). rbcop has no Ruby VM to profile, so it reports what it can
  measure: `--profile` writes the wall time spent in each cop (summed over files and threads) to
  `<project root>/tmp/rbcop-profile.txt` and prints `Profile report generated at <path>`;
  `--profile --memory` also prints `Building memory report...` and writes the peak resident set
  size to `tmp/rbcop-memory.txt` (`Memory report generated at <path>`). As in RuboCop `--profile`
  turns the result cache off unless `--cache` comes before it, and `--memory` without `--profile`
  does nothing. Without a Gemfile (no project root) RuboCop fails; rbcop writes under the working
  directory. rbcop writes the reports only inside the working directory and the command-line paths
  (as for `-a`) and never through a symlink (`tmp` or the report file); otherwise it prints
  `rbcop: not writing the --profile report: <reason>` to stderr instead of the `generated at` line.
- `--changed=REVISION` with a revision that starts with `-`: RuboCop passes it to `git diff` as an
  option, so `--changed=--output=FILE` makes git write FILE and RuboCop then inspects nothing
  (exit 0). rbcop passes `--end-of-options` first, so git reads it as a revision and the run fails
  with git's message (`Error: --changed could not ask git which files changed: fatal: option
  '--output=FILE' must come before non-option arguments`, exit 2). Every other revision gets the
  same output as from RuboCop.
- The server options (#293): rbcop runs in process and never starts a server, so none is ever
  running. They are taken out of the arguments and checked as RuboCop::Server::CLI does (same
  `cannot be specified together` / `cannot be combined with` errors, exit 2); then `--server-status`
  prints `RuboCop server is not running.`, `--stop-server` warns it, `--start-server` exits 0 without
  RuboCop's `RuboCop server starting on <host>:<port>.` line, `--restart-server` only warns from its
  stop half, and `--server`, `--no-server` and `--no-detach --server` lint in this process (RuboCop
  prints the starting line first, and with `--no-detach` serves in the foreground instead).
- `-r/--require`, `--plugin` and custom formatter classes (`--format MyFormatter`, `::My::Formatter`)
  load Ruby code (#287): rbcop hands the whole run to RuboCop (the fallback's command, README
  "Plugins and custom cops") with the same arguments, standard streams and exit status, so the
  output is RuboCop's. This holds for `--plugin` of a natively implemented plugin too. With no
  RuboCop found, or `RBCOP_FALLBACK=0`, they are refused (exit 2). The server options were taken
  out first, so RuboCop lints in process too.
  - In a config file, `plugins:` / `require:` of a
    plugin rbcop implements natively (docs/plugins.md) runs its cops; any other gem merges its
    default configuration and its cops run in the fallback. A `require:` of a gem that is not a lint_roller
    plugin is a plain `require`: rbcop reads the files that feature reaches through literal
    `require`/`require_relative` lines inside its gem (every file under `lib/` when one requires a
    computed path; none of the rubocop gem's own, which RuboCop has loaded already), registers the
    cop classes found there, and merges the gem's `config/default.yml` only when one of those files
    sets the default configuration (an extension's `Inject.defaults!`). Conditions on a require
    line are not evaluated.
  - `-P/--[no-]parallel` and `--raise-cop-error` are accepted and have no effect (rbcop always
    lints in parallel), except that `--no-parallel` keeps the RuboCop fallback child in one
    process; `-P` with `AllCops: UseCache: false` fails as in RuboCop.
- The cops of a loaded plugin rbcop does not implement (`--show-cops`, `--list-enabled-cops-for`,
  `--show-docs-url`, `--only`, directives, the skipped-cops notice) are the cop classes its gem's
  `lib/` defines, found by reading the `module`/`class` nesting (`RuboCop::Cop::<Dept>::<Name>`
  descending from a cop base class, without `exclude_from_registry`; `extend AutoCorrector` marks
  `# Supports --autocorrect`). A cop class defined by metaprogramming is not seen; a gem whose
  `lib/` yields no cop class falls back to its default.yml cop names, and then also counts any
  `Dept/Name` made of class or module names in its `lib/` as known. The same goes for a local
  `require:` file (the files it requires in turn are not read); one with no cop class rbcop can
  read leaves every name outside the known departments known.
- A loaded plugin rbcop does not implement that defines no cops (rubocop-erb, rubocop-md) acts
  through Ruby code run inside RuboCop (rubocop-erb extracts the Ruby from each ERB template;
  rubocop-md adds Markdown files to the targets). rbcop merges its default.yml (rubocop-erb's
  `**/*.erb` Include and its Exclude lists, Lint/Syntax's included), names the plugin in the
  not-running notice, and runs none of its cops on the files the plugin's `AllCops: Include`
  brings in: they count as inspected, with no offenses. With the fallback RuboCop runs every
  cop on those files instead. Files a plugin adds from Ruby (rubocop-md's `.md` files) are not
  inspected at all.
- Cops rbcop does not implement (a non-native plugin's, custom cops from a `require:`d local Ruby
  file) run in the RuboCop fallback, on by default when a RuboCop is found (#287; README, "Plugins
  and custom cops"). With none found, or `RBCOP_FALLBACK=0`, rbcop skips them and names them on
  stderr (plus a line saying how to get a RuboCop when none was found). A RuboCop that fails to
  run (exit status other than 0 or 1, or no complete report) is an error, exit 2. What a fallback
  cop prints on its own (rubocop-require_tools' `Note: Could not load` lines) reaches stdout
  before rbcop's report rather than interleaved with the offenses, as RuboCop prints it.
  `--stdin` and `--diff` without `RBCOP_FALLBACK=1` skip the fallback with the notice (with it,
  `--stdin` hands the child the same source, #812).
  A cop rbcop implements whose class a `require:`d local file defines or reopens (`class
  RuboCop::Cop::Style::OneClassPerFile`, compact or in nested `module` lines) counts as such a
  custom cop, so RuboCop runs the patched class (#801). So does one whose class, as the RuboCop
  child finds it once the config is loaded, is not RuboCop's or a native plugin's own: a class
  registered under its badge in a form rbcop cannot read (`Class.new`, #809), or one with a module
  prepended or included, or a method defined, from a file outside those gems and Ruby's library.
  The child reports it and runs it; rbcop's port does not. Without the fallback (none found,
  `RBCOP_FALLBACK=0`, or no other reason to start RuboCop) such a patch is not seen, and rbcop's
  own port runs. A patch to a module cops share (a mixin under `RuboCop::Cop`) is seen only for
  the cops RuboCop has loaded by then (it loads most lazily).
  What required code prints on stderr while it loads (Ruby's `already initialized constant`
  warnings, #804) reaches stderr from the fallback, but after rbcop's own config warnings, where
  RuboCop prints it before them, and once per RuboCop start (one per file under `-F` with `-a`/`-A`).
  The RuboCop child parses only the files one of its cops may inspect (#805): RuboCop's own
  Include/Exclude and `relevant_file?` for the cops enabled in each file's config, or a directive
  in the file that may opt one in. A file RuboCop would fail to parse then fails nothing when no
  fallback cop inspects it. With the result cache on, its offenses are kept in rbcop's cache,
  keyed also on the RuboCop command and the contents of the Ruby files the child has loaded once
  its config is read (as ResultCache.source_checksum): the child reports those before inspecting
  any file and skips the files rbcop has offenses for. Nothing is kept for a file a cop raised an
  error or a warning on. Where a cop enabled in the file's config declares an external dependency
  (`external_dependency_checksum`), the key also has the checksum RuboCop's own cache uses, that of
  the config's cops together (#1001). As there, a cop that returns nil counts as having none, and a
  checksum that raises ends the run with exit 2 (in rbcop also under `--cache false` when the child
  inspects in parallel, where RuboCop asks for no checksum). The child takes the checksums of all
  configs before it inspects the first file, RuboCop as it reaches each config. One case is never
  kept: a file with a directive that may opt in a cop with an external dependency that its config
  disables. RuboCop leaves that cop out of its checksum, so its own warm run can report old offenses
  there; rbcop has the file inspected on every run. An error RuboCop does not rescue
  (NotImplementedError), in a fallback cop or its checksum, ends rbcop's run with exit 2 and
  RuboCop's with 1. What a fallback cop's constructor
  does (output, say) may happen a different number of times than in RuboCop, and what cops print
  while inspecting may come in another order: the child inspects
  several files in RuboCop's parallel worker processes, whose count depends on the machine, also
  where RuboCop itself would run one process (`--cache false`, `-F`, options other than output
  ones), unless `--no-parallel` or `AllCops: UseCache: false` is given (#831). Its result cache
  is then a fresh directory of its own, removed after the run, so it never reports cached
  offenses. Side effects inside a fallback cop's `relevant_file?` may run twice per inspected file (rbcop's file
  selection asks it too); output and exit status are unaffected.
- With `-a`/`-A` the RuboCop fallback corrects first, in as many rounds as it needs, and rbcop then
  corrects the result; RuboCop runs all the cops in every round. Each fallback offense is located in
  the source of the round that found it, as RuboCop does (#1007), so positions match when only
  fallback cops correct a file. When rbcop's own cops correct the same file too, two kinds of
  position (line, column, the JSON formatter's `begin_pos`/`end_pos`, the source line quoted) can
  differ, by what the other side's corrections moved or changed:
  - a fallback offense that is left is located in the source before rbcop's corrections, RuboCop's
    in the source after all of them: `$a` in `p(:a => $a)`, which Style/HashSyntax corrects to
    `p(a: $a)`, is at 1:9, for RuboCop at 1:6;
  - an offense rbcop corrects is located in the source after the fallback's corrections, RuboCop's
    in that of the round that corrected it, often the first: with a fallback cop correcting `foo` to
    `barbar`, Style/StringLiterals finds the string of `foo "a"` at 1:8, RuboCop at 1:5.
- Cops rbcop cannot run (a non-native plugin's, custom cops): Lint/RedundantCopDisableDirective
  never reports a directive naming one, nor a `disable all` while any is loaded, unless the config
  disables it (#813), nor a directive naming a department with an enabled one (#905), since their
  offenses are unknown (RuboCop reports those that turn out redundant). With custom cops loaded, a
  directive naming a cop in a department rbcop does not know is not reported as unknown.
- A native plugin uses its vendored default.yml and pinned behaviour whatever version of the gem is
  installed, and works when the gem is not installed (RuboCop fails to load it then).
- Remote `inherit_from` URLs are fetched by `ruby` on PATH running RuboCop's RemoteConfig
  (src/config/remote_config.rb): the same cache file, refresh rule, redirects and messages. When
  a download fails rbcop prints RuboCop's message without its backtrace. Without a runnable
  `ruby` the entry is skipped with a warning.
- ERB in a config file is rendered by `ruby` on PATH (from the file's directory), not inside
  RuboCop: the template sees the standard library and `Gem.loaded_specs["rubocop"]` (version
  1.93.0), but not RuboCop's own constants (`RuboCop::Version`). A template that raises prints its
  message and its `(erb)` frames, not RuboCop's backtrace. Without a runnable `ruby` the file is
  parsed as plain YAML with a warning.
- Sources whose magic comment names another encoding (`# encoding: iso-8859-1`) are transcoded to
  UTF-8 as RuboCop's Ruby does it (tables from `scripts/encodings.rb`), with its Lint/Syntax
  message for a byte sequence the encoding rejects or cannot convert (`"\xa4" followed by "\""
  on euc-jp.`), and autocorrected as RuboCop does: the corrected source is written as UTF-8 and
  read back through the magic comment's encoding again, so its non-ASCII text turns to mojibake
  on each later pass (or into a transcoding error). The tables cover every single-byte and
  multibyte encoding Ruby converts. Sources in UTF-16/UTF-32/UTF-7 (where RuboCop raises
  `incompatible character encodings`) are inspected with invalid UTF-8 bytes replaced and never
  autocorrected.
  Sources that must be UTF-8 and are not get RuboCop's `Lint/Syntax: Invalid byte sequence in utf-8.`
  In a binary source the regexp cops report RuboCop's ranges (pattern character indexes used as byte
  offsets, so a range after a multibyte character is off by its extra bytes), but `-a` and `-A` edit
  the element itself: RuboCop edits at the shifted offset and can cut a character in half.
  Style/SymbolArray's correction writes non-ASCII elements as they are (`%i[é]`), where RuboCop's
  has byte escapes (`%I[\xC3\xA9]`).
- RuboCop's formatters abort the whole run (`invalid byte sequence in UTF-8` from `String#tr`)
  when an offense message quotes invalid UTF-8 (from a non-UTF-8 source); rbcop reports the file and
  goes on. Sources with an `ascii-8bit` or `binary` magic comment: see the deliberate differences above.
- On Windows, offenses from the RuboCop fallback are not kept in rbcop's result cache (its
  handshake passes the child a pipe as fd 3), so every run starts RuboCop for them. Files other
  than corrected sources (`.rubocop_todo.yml`, `--out`) are written with LF; RuboCop writes CRLF.
- RuboCop cop crashes on odd input are not reproduced: RuboCop prints `An error occurred while ...`
  and exits 1 where rbcop's port inspects the file normally (Layout/EmptyLinesAroundMethodBody on
  `def foo(bar` / `    )end`, Style/NegativeArrayIndex, Style/HashConversion, Style/RequireOrder).
  Cop errors from config values (MinBodyLength / MinBranchesCount not a positive Integer,
  SafeNavigationChainLength `Max` 0 or less, a zero indentation width with tabs, #114) are
  reproduced, and so are a cop's numeric settings given as a String, Symbol or Float (`Max: "80"`,
  `Max: :a`, `Max: 1.5`; #610, #620, #621): each cop reads one where and as its RuboCop counterpart
  does. A bare `cop_config['Max']` that is compared or added raises on anything but a number
  (`"80"`, `:a`, `~`, `true`, a list; a cop error), and a Float is compared as it is and printed as
  Ruby prints it (`1.5` in `#{}` / `%s`, truncated by `%d`); `Integer(...)`
  (Minitest/MultipleAssertions, RSpec/MultipleExpectations, RSpec/NestedGroups,
  Performance/CollectionLiteralInLoop, Performance/RedundantMerge) takes a numeric String (`"3"`,
  `"0x3"`, `"1_0"`), truncates a Float and raises on a Symbol or another String; a Float
  `Layout/LineLength` `Max` makes that cop raise at its first too-long line (a Float range), as in
  RuboCop, and is compared as a Float by the cops reading it. Exceptions: a String
  `Metrics/ParameterLists` `Max` makes RuboCop crash (`undefined method 'line' for nil`, exit 2) at
  the first args node without a location, a cop error at the def or block in rbcop; other cops
  reading a String or Float `Layout/IndentationWidth` `Width` get the default or the truncated width
  (RuboCop raises or computes with the Float where they use it); a Float
  `Layout/EmptyLineBetweenDefs` `NumberOfEmptyLines` whose difference to the count truncates to 0
  (`0.5`, one blank line) gives an offense without `[Correctable]`. And so are list settings given
  as a YAML String (#440, #474): each cop reads one as its RuboCop counterpart does, a substring
  test where the cop calls `include?` on the bare setting, a cop error where it calls an Array-only
  method (`map`, `any?`, `each`, `join`, `+`, `-`), a one-element list where it wraps the setting in
  `Array()`. A list set to `~` (#500) is removed by the merge: a cop that reads it bare
  (`cop_config[key]`) raises on nil, one that reads it with `fetch(key, default)` or `|| []` gets
  the default. A String Naming/PredicatePrefix `ForbiddenPrefixes` ends the run (exit 2) with
  RuboCop's `undefined method 'each' for an instance of String`, without the backtrace. Order of cop
  errors: rbcop's `N errors occurred:` summary is sorted, RuboCop's is in raise order; and errors
  printed as they happen come from on_file cops (RuboCop's on_new_investigation) after the node
  walk's, where RuboCop prints them first. A directive naming a bare cop name two departments share
  (AmbiguousCopName) ends the run at its file as in RuboCop, with the same cop errors and `no
  department given` warnings. The VariableForce cops (Lint/UselessAssignment, the unused-argument
  cops, ...) run as one force in RuboCop, so only the first hook to add an offense errors, without a
  location: rbcop picks that cop by the earliest force event (a declaration for
  Lint/ShadowingOuterLocalVariable, leaving the innermost scope around the offense for the others,
  then team order), which can pick another cop when the flagged variable belongs to an outer scope.
- Lint-time cost audit (done; `tests/hostile_inputs.rs` runs the generated inputs). What remains
  is size-driven, not value-driven, and shared with RuboCop's algorithms:
  - Prism is quadratic on long `a && a && ...` chains (100k operands: 16 s, Ruby's Prism 21 s)
    and on huge decimal integer literals (800k digits: 0.85 s per parse; token cops lex again).
  - `-A` on code nested hundreds of levels deep runs up to 200 correction iterations over text
    that grows with depth squared (300 nested one-line `def`s: about 50 s before the infinite-loop
    error). Inspection alone stays under a second at the depth limit.
  - Lint/UselessAssignment's did-you-mean is O(useless assignments x variables) per scope
    (20k distinct variables in one scope: over a minute).
- Regex audit (done): regexes built from source or config either use `ruby_regex` /
  `ruby_regex_classes` (Ruby's ASCII `\s \w \d`) or `regex::escape` a literal name. Fixed:
  `directives::DIRECTIVE`, Lint/CopDirectiveSyntax (also its `lstrip`/`split`/`strip`, which are
  ASCII-only in Ruby) and `statement_modifier::first_line_comment` matched Unicode whitespace or
  word characters (`# rubocop:disable`, `# rubocop:disable Foo/Baré`). Checked equal to
  RuboCop: Lint/UselessTimes and Style/DirectiveScope (Ruby's `\b` is Unicode-aware, like the
  regex crate's), Naming/PredicatePrefix (RuboCop interpolates NamePrefix unescaped too, behind the
  same `start_with?` check), Style/NumericLiterals (AllowedPatterns are already `ruby_regex`),
  Naming/InclusiveLanguage, Style/ConditionalAssignment, Style/MagicCommentFormat (static).
- `AllCops/UseProjectIndex` (#295) builds the index with vendor/rubydex (the rubydex 0.4.1 gem's
  Rust core), so rbcop behaves as RuboCop does with that gem installed, never as RuboCop without it
  (the "rubydex gem is not installed" warning and file-local fallback).
  `AllCops/ProjectIndexIncludesGems` (#675) asks the project's `ruby` for the bundle's gem
  sources (`Bundler.load.specs`), so it needs `ruby` on PATH; without one rbcop warns
  `rubydex bundle indexing failed: cannot run ruby: ...` and indexes the project only. Bundler
  runs in its own process: when a config's `inherit_gem` already made RuboCop call
  `Bundler.load`, what Bundler prints (`Resolving dependencies...`) appears at index time in rbcop
  instead of at config load.
- LineLength: the unbracketed `rescue A, B` array is checked as a breakable collection, but is not an
  ancestor of calls inside the exception list (`contained_by_breakable_collection_on_same_line?`).
- Look-alike code kept on purpose (different semantics, not duplicates):
  - Parser-parent walkers: lint/constant_definition_in_block treats a multi-statement body inside
    parentheses as one parser `begin` (the parentheses), where `helpers::parser_parent` stops at the
    StatementsNode; style/double_negation builds the whole ancestor chain with cop-specific frames
    (begin end offsets, `define_method` blocks, interpolation); style/access_modifier_declarations
    classifies its parent with statement-list details (index, header bound, `kwbegin`);
    layout/first_argument_indentation returns no parent for a call owning a block, then defers to
    the helper.
  - `value_used?` look-alikes: style/alias ports `alias_method_value_used?` (send argument or
    assignment value) and style/block_delimiters ports its own `return_value_used?` (through
    `begin`s to an assignment or send); neither is rubocop-ast `Node#value_used?`.
  - Bundler/GemComment already takes leading comments from `helpers::comment_association`; its
    private `Associate` walker ports the rest of `Comment::Associator` (trailing and interior
    comments of the gem call's descendants), which the helper does not cover.
  - Naming/BlockForwarding's `LocalUse` is `each_node` (the body root counts) and skips only an
    lvar under block_pass; `helpers::local_references` is `each_descendant` (root excluded) and
    skips lvars under splat, kwsplat and block_pass.
  - Parser-shaped views of Prism: `helpers::parser_parent` (nearest parser parent, an index into
    `cx.ancestors`), `ast::parser_ancestors`/`parser_ancestor_ranges` (ancestor frames), and
    `helpers::parser_path` (send/csend/block/begin frames with names and call operators for a
    descendant found below the visited node, splitting a call with a block into block + send) answer
    "what is above this node" and differ in how they classify `begin` (parser_path counts
    parentheses and multi-statement bodies; `ast::frame` only an explicit `begin`). The tree builders in
    `helpers::variable_force` (whole program, only scopes, local variables and control flow, other
    nodes hoisted away) and `helpers::nil_receiver_checker` (one subtree, every node with children,
    receivers, arguments, when/pair/asgn/rescue shapes and block argument names) build different
    node sets with different fields. One shared full-fidelity parser tree would serve both, but it
    is a rewrite of two large ports rather than a dedupe; the ancestor helpers work on
    `cx.ancestors` directly, so moving them onto a tree would add a tree build per file for cops
    that only need a parent.
- Style/DirectiveScope runs on the program node, so its later -A iterations print fewer
  `no department given` warnings than RuboCop's. (Its cop errors carry no location, as RuboCop's
  on_new_investigation ones, #578.)
- Style/DirectiveScope treats only ported cops as disabled by default config; an `enable X` ...
  `disable X` pair for an unported, default-disabled cop can differ (not hit by the gates).
- Config validation (`src/config/validator.rs`: ConfigValidator, ConfigObsoletion,
  Config#deprecation_check, check_target_ruby; scenarios `tests/scenarios/config_*`) matches
  RuboCop's stderr and exit status, with these differences:
  - Cops RuboCop knows from its registry rather than from default configs: a plugin's cops count
    as known when every part of the name is a class or module defined in the plugin gem's `lib/`
    (cops registered without a `config/default.yml` entry, e.g. rubocop-discourse's). A local
    `require:` file, or a plugin gem with neither `config/default.yml` nor a cop class rbcop
    can read, turns unrecognized-cop errors
    off for the run. A `plugins:`/`require:` entry Ruby cannot load stops the run with RuboCop's
    `cannot load such file -- <feature>` and exit 2 (without the backtrace that follows it there);
    without a `ruby` on PATH, gems cannot be looked up and only turn those errors off. Did-you-mean
    suggestions use the default config's cop names, so a plugin cop missing from its
    `default.yml` is never suggested.
  - Suggestions with equal Jaro-Winkler scores can come out in a different order: Ruby's
    `sort_by` is not stable (`Minitest/AssertEqualz` lists `AssertTruthy` before `AssertOutput`;
    RuboCop the other way round).
  - A file loaded again (an inherited or parent config) repeats the warnings of its first load;
    RuboCop validates it again, with the plugins loaded since.
  - Configs are resolved before inspection starts, so a subdirectory config's warnings come before
    the `--only`/`--except` name warnings, where RuboCop prints them when it reaches that
    directory's first file. An invalid subdirectory config still stops the run at its first file,
    after the files before it are reported (as in RuboCop), unless finding the targets loaded it
    first: an extensionless file there makes TargetFinder#ruby_executable? read its directory's
    `RubyInterpreters`, and the run ends before anything is reported.
  - Where RuboCop crashes with a backtrace on a wrong value (a String `Include` or `Exclude`,
    `TargetRubyVersion: true`), rbcop prints the same first line and exits 2. A non-String
    `FailLevel` and a non-Hash section under an unknown name are not reproduced.
  - RuboCop's backtrace for a bogus `-f` formatter is not printed.
  - A `plugin_class_name` naming another plugin's plugin class (`rubocop-performance:
    {plugin_class_name: RuboCop::Rails::Plugin}` after rubocop-rails, #590): RuboCop integrates
    that plugin's rules and leaves the gem's own cops unconfigured (each runs, enabled, with no
    parameters); rbcop loads the gem as with its own plugin class.
  - `-c FILE`: the `Using ... configuration` warning for a deprecated cop name shows the expanded
    path; RuboCop shows the argument as given.
- YAML: a plain `:name` value loads as a Symbol (`Value::Sym`) and a quoted `':name'` as a String,
  so `--show-cops` dumps them apart; mapping keys do not keep the distinction (a quoted `':q':` key
  is dumped as the symbol `:q:`).
- YAML aliases share their anchored node (`Arc`), so nested aliases load in linear time as in Psych,
  and `--show-cops` writes a shared Array or Hash once, with Psych's `&1` / `*1` (#592). RuboCop's
  in-place change of a shared value is followed for `Exclude` (`map!`) only.
- YAML: `.rubocop.yml` is read by a Rust port of libyaml 0.2.5's reader, scanner and parser
  (src/yaml), Psych's TreeBuilder (with RuboCop's duplicate-key handler) and ToRuby with RuboCop's
  restricted class loader, so tokens, errors (problem, context and context mark) and loaded values
  are Psych's; `--show-cops` writes values through Psych's YAMLTree rules and a port of libyaml's
  emitter (#560-#567, #569-#574, #580). Differences left:
  - A null or anchored empty mapping key (`{?}`, `{&a : b}`) is dropped where Psych keeps a nil/""
    key, and a non-String key (`15:`) is turned into a String (so `1:` and `'1':` are one key);
    RuboCop crashes later on some of these (`undefined method 'start_with?' for an instance of
    Integer`).
  - An alias inside its own anchored collection (`&a [*a]`) is an unknown anchor (Psych makes a
    recursive Array); `!!omap [...]` loads as a plain Hash (Psych's dump keeps the `!!omap` tag);
    a `!!binary` value with non-ASCII bytes loads as a UTF-8 String (invalid bytes replaced), which
    `--show-cops` writes as text where Psych writes `!binary` and base64; `!ruby/encoding`,
    `!ruby/class Regexp` / `Symbol`, ivars of `!ruby/hash-with-ivars` / `!str` mappings and
    `!ruby/regexp` sources Onigmo rejects are not reproduced.
  - rubocop-rails' `config/database.yml` read (`YAML.unsafe_load_file`, #598) loads a date, a
    timestamp or a `!ruby/...` object as nil; a class Ruby cannot resolve raises there (a cop error).
  - Nesting deeper than 1000 levels fails with `stack level too deep` (Ruby's limit depends on
    its stack: about 1000 mappings, 1400 sequences). Deliberate (#591): RuboCop dies there with an
    uncaught SystemStackError (exit 1); rbcop prints the message and exits 2.
  - The Ruby backtrace RuboCop prints after the message is not reproduced.
- Rails/HttpStatus, Rails/UnusedRenderContent and RSpecRails/HttpStatus read
  `Rack::Utils::SYMBOL_TO_STATUS_CODE` from the Rack RuboCop has loaded, whose names and codes
  differ across releases (Rack 3.1 renamed `:unprocessable_entity` to `:unprocessable_content`).
  rbcop takes the `rack` version locked in the target's lockfile, as `requires_gem 'rack'` does for
  the HttpStatusNameConsistency cops, and the newest table without one. That is the Rack a
  `bundle exec rubocop` run loads; RuboCop run outside Bundler loads the newest installed Rack.
- rubocop-sorbet (#760):
  - The TargetSorbetVersion cops (Sorbet/ObsoleteStrictMemoization,
    Sorbet/BuggyObsoleteStrictMemoization, Sorbet/RedundantTLet and Sorbet/RedundantTLetForLiteral)
    read the sorbet-static version from the lockfile Bundler finds (`BUNDLE_GEMFILE`, else `gems.rb`
    or `Gemfile` upward from the working directory; `BUNDLE_LOCKFILE` or the lockfile next to it).
    With a Gemfile and no lockfile, `Bundler.locked_gems` is nil and RuboCop raises: from
    ObsoleteStrictMemoization's and BuggyObsoleteStrictMemoization's `relevant_file?` the whole run
    stops (`undefined method 'specs' for nil`, exit 2); rbcop reports a cop error per file there
    instead. A lockfile Bundler cannot parse is read as having no sorbet-static.
  - Sorbet/EnforceSignatures translates between sig blocks and RBS comments as Spoom does. Two kinds
    of offense are still reported `[Correctable]` with the correction withheld, on purpose: a
    signature whose quoted name or symbol key is no identifier (Spoom prints it unquoted, which can
    turn a comment's text into code; RuboCop reports a cop error when the result is no Ruby, and
    so does rbcop), and a translation with enough non-ASCII text that RuboCop cuts
    off its end (it slices bytes with a character offset and writes the broken signature).
- rubocop-rspec family:
  - RSpec/SpecFilePathFormat with `EnforcedInflector: active_support` uses
    ActiveSupport's default inflections; the project's `InflectorPath` file is not evaluated.
    A missing `InflectorPath` file is a cop error on every spec file that reaches the inflector
    (one top-level example group on a constant, not skipped by `IgnoreMetadata`). RuboCop raises
    it once per process: `ActiveSupportInflector.prepare_availability` sets `@prepared` before it
    raises, so only the first such file in inspection order gets the error. When rubocop-rails is
    also loaded (it requires `active_support/inflector`), RuboCop checks the later files with
    ActiveSupport's default inflections and reports their offenses; without it, every such file
    errors, as in rbcop. Which file RuboCop errors on depends on its process state (the order it
    inspects files in, one process), and rbcop lints files in parallel, so rbcop keeps the
    per-file error: with rubocop-rails loaded it reports N cop errors where RuboCop reports one
    error and the other files' offenses (checked with RuboCop 1.91, rubocop-rspec 3.10.2 and
    rubocop-rails 2.38.0, #451).
  - A rubocop-rspec `Language` list set to `~`: a stabby lambda (`-> { }`) is a parser `block`
    whose send part the cops' `(block (send nil? #List ...) ...)` patterns ask the nil list of, so
    RuboCop reports a cop error at each lambda for every block cop that asks it; rbcop's block
    cops see calls only and report none there (checked with rubocop-rspec 3.10.2, #575).
