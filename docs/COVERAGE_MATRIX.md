# SlopGate coverage and acceptance matrix

> This is the original planning document. See [implementation status](IMPLEMENTATION_STATUS.md) for tested behavior, remaining work and [current results](benchmarks/implementation/README.md).

Proposed scope for the [implementation plan](IMPROVEMENT_PLAN.md) · 18 December 2026

**Read every row as a delivery target.** A row becomes verified only when its versioned host, adapter and evidence tests pass. These tool choices are candidates to validate in the first implementation spike. They are not a list of installed dependencies.

## How the targets were selected

Use the all-respondent usage order in Stack Overflow’s 2026 [language data](https://survey.stackoverflow.co/2026/technology/data/languages) and [database data](https://survey.stackoverflow.co/2026/technology/data/databases). This measures developer usage among survey respondents. It does not measure global market share. Source data © Stack Exchange Inc., [ODbL 1.0](https://opendatacommons.org/licenses/odbl/1-0/). The selections and engineering test cases below are SlopGate design decisions.

- Select 30 named programming families. Count HTML/CSS, SQL, Bash/shell and PowerShell separately so those requirements do not consume any of the 30 slots. Exclude “Other”. Include MicroPython under Python with its own runtime evidence. Treat Assembly and Lisp as families with explicit first profiles.
- Select ten distinct SQL engines in survey order. Exclude nonrelational systems, unspecified responses and hosted variants of the same engine. For example, [Supabase uses PostgreSQL](https://supabase.com/docs/guides/database/overview). Label its extensions separately. Recheck the list annually. Preserve existing support when ranks change.
- Coverage includes server operation on Windows, Linux and macOS. For platform-specific runtimes the server may delegate to an approved native worker. A target without a suitable worker stays UNVERIFIED. Never claim a local run for remote evidence.

## Programming languages

Waves A, B and C prioritize shared infrastructure and available native runners. Each family needs discovery, symbol and dependency extraction, a native check, a real behavioral runner, a broken starter, a valid repair and an independent fault. See the [support contract](IMPROVEMENT_PLAN.md#support-contract).

| ID | Family | Wave | Candidate build and test evidence | Required differentiating fixture |
| --- | --- | --- | --- | --- |
| L01 | JavaScript | A | Node, package manifest, node:test, Jest or Vitest reports | ESM vs CommonJS resolution, rejected promises and timers |
| L02 | Python | A | CPython, pytest, unittest, separate MicroPython worker | Parametrized discovery, resource cleanup on failure, device-specific imports |
| L03 | TypeScript | A | TS compiler project references, TSX, Vitest or Jest | Path aliases, strict null checks and emitted runtime behavior |
| L04 | Java | A | Maven or Gradle, JUnit XML | Multi-module tests, filters and transaction rollback |
| L05 | C# | A | .NET SDK, solution graph, TRX | Async cancellation, nullable references and target frameworks |
| L06 | C++ | A | CMake, compile database, CTest or GoogleTest | Header changes rebuild dependents, lifetime checks on supported hosts |
| L07 | C | A | GCC, Clang or MSVC, CTest plus sanitizer jobs where available | Bounds, integer width and multi-file linkage |
| L08 | Rust | A | Cargo metadata, check, test and doctests | Workspace features, ignored cases and mixed binary summaries |
| L09 | PHP | B | Composer, PHP lint, PHPUnit | Autoloading, coercion and database rollback |
| L10 | Go | A | Go modules or workspaces, go test JSON | Multiple packages, subtests and a separate race-enabled job |
| L11 | Kotlin | B | Gradle JVM, Kotlin compiler, JUnit | Coroutine cancellation, nullability and mixed Java projects |
| L12 | Lua | B | Lua or LuaJIT profiles, luac, Busted | Module paths, nil and multiple returns |
| L13 | Assembly | C | NASM x86-64 and LLVM AArch64 profiles, ABI harness on matching workers | Calling convention, register preservation and boundary lengths |
| L14 | Swift | B | SwiftPM, XCTest or Swift Testing | Concurrency and Foundation differences across claimed platforms |
| L15 | Ruby | B | Bundler, RSpec or Minitest | Encoding, implicit conversions and exception propagation |
| L16 | Dart | B | Dart analyzer and test JSON, separate Flutter runner | Async streams, null safety and widget disposal |
| L17 | R | B | R package check, testthat | Missing values, vector recycling and deterministic seeds |
| L18 | Nix | C | Pinned Nix evaluation, flake checks and derivation assertions in isolation | Missing inputs, pure evaluation and actual build failures |
| L19 | GDScript | C | Pinned headless Godot with GUT or GdUnit4 | Scene resources, signals and lifecycle cleanup |
| L20 | Visual Basic .NET | B | VB project, .NET SDK, TRX | Option Strict, conversions and cross-project calls |
| L21 | VBA | C | Exported modules, isolated Office worker and instrumented test workbook | Workbook event restoration, locale and failure cleanup |
| L22 | Groovy | B | Gradle, Groovy compiler and Spock | Dynamic dispatch, data tables and fixture isolation |
| L23 | Perl | B | Perl syntax check in worker, prove with TAP | Context sensitivity, Unicode and failed subtests |
| L24 | MATLAB | C | Licensed MATLAB worker, matlab.unittest reports | Column-major indexing, numeric tolerances and dimensions |
| L25 | Zig | C | Version-pinned Zig build and test | Allocator failure and leak checks |
| L26 | Lisp | C | First profile Common Lisp, SBCL, ASDF and FiveAM | Reader/package resolution and macro expansion |
| L27 | Elixir | B | Mix, ExUnit event formatter | Supervision and isolated process failures |
| L28 | Objective-C | C | Clang, Apple SDK and XCTest on macOS | ARC, bridging and test bundle loading |
| L29 | Haskell | C | Cabal or Stack, Hspec and seeded QuickCheck | Lazy exceptions, shrinking and executable properties |
| L30 | Scala | B | sbt, ScalaTest or MUnit | Cross-build versions, pattern matching and async failures |

Preserve existing Clojure, F#, Julia, Solidity and other scanners as separately labeled capabilities. Prioritize Fortran, Delphi, Erlang and additional embedded targets next when project usage warrants them. Disambiguate .m, .h, .pl, .fs, .s, extensionless scripts and generated sources using manifests, content and user overrides. An Octave run cannot establish MATLAB compatibility. A VB.NET build cannot establish VBA behavior.

## SQL engines

Use one portable relational fixture and engine-specific variants. Record server version, compatibility mode, collation, time zone, extensions and schema fingerprint. A parser check or dry run earns syntax evidence only. Test execution must use a disposable, explicitly configured database, never an inferred production connection. Cloud and licensed jobs have an owner, budget and teardown check. Without access, report the affected capability as UNVERIFIED.

| ID | Engine or dialect | Wave | Candidate execution path | Required differentiating fixture |
| --- | --- | --- | --- | --- |
| D01 | PostgreSQL | A | PostgreSQL service and psql or driver | Dollar-quoted routines, conflict targets, JSONB and concurrent updates |
| D02 | SQLite | A | Local temporary file, SQLite library or CLI | Independent connections, targeted conflicts, CHECK, NOT NULL, rollback and file release |
| D03 | MySQL | A | Versioned service and native client | SQL modes, delimiter handling, duplicate keys and implicit commits |
| D04 | SQL Server / T-SQL | A | SQL Server worker and sqlcmd or driver | GO batches, identity, OUTPUT and transaction error handling |
| D05 | MariaDB | B | Dedicated MariaDB server and client | Stored routines, sequences and version-specific returning behavior |
| D06 | Oracle Database / PL/SQL | B | Approved Oracle worker and SQLcl or driver | Slash-terminated blocks, binds, sequences and empty strings |
| D07 | BigQuery / GoogleSQL | C | Disposable dataset, dry run then capped execution | Arrays, UNNEST, partition filters and scanned-byte limits |
| D08 | DuckDB | B | Embedded engine with fixture-local data | Parquet, nested types, NULL and grouping semantics |
| D09 | H2 | B | JVM and real H2 database | In-memory connection lifetime, identity and explicit compatibility modes |
| D10 | Snowflake | C | Restricted temporary schema and metered warehouse | QUALIFY, VARIANT, identifier case, time zones and cost limits |

Next profiles include Databricks SQL, Access SQL, ClickHouse, Db2 and Redshift. Treat SQL embedded in strings, migrations, stored routines, query builders and ORM calls as separate extraction problems. Keep host source spans. Do not execute interpolated or unresolved SQL.

**Every engine** must pass seeded CRUD, NULL and duplicate handling, decimal and timestamp boundaries, parameter binding, migration rehearsal, expected failure, ordered vs unordered results and cleanup checks where supported. Use explicit unsupported flags for unavailable semantics. Compare row contents and schema state. Test restore from a snapshot where rollback is unavailable or unreliable. Require separate review outside the MCP for any real deployment. For SQLite, distinguish [conflict algorithms](https://www.sqlite.org/lang_conflict.html) from [targeted UPSERT](https://www.sqlite.org/lang_upsert.html).

## Terminal hosts, shells and process execution

[Windows Terminal](https://learn.microsoft.com/en-us/windows/terminal/) is a terminal host. Track host, shell, execution OS and child program separately. The MCP server must also work with pipes and no interactive terminal.

| ID | Host and environment | Required profiles | Acceptance cases |
| --- | --- | --- | --- |
| T01 | Windows Terminal and classic console | PowerShell 7, Windows PowerShell 5.1, cmd.exe and approved .cmd/.bat scripts | Spaces, percent and delayed expansion, UTF-16 output, code pages, UNC and long paths, job cleanup |
| T02 | Windows Unix environments | Git Bash/MSYS2 and WSL2 Bash as distinct workers | Path rewriting, drive mappings, permission bits, CRLF, stdin and signal delivery |
| T03 | Linux terminal and headless CI | Bash, POSIX sh with dash and BusyBox ash, zsh, fish, PowerShell 7 | Process groups, pipes, permissions, locales, no TTY, cancellation and orphan prevention |
| T04 | macOS Terminal and iTerm2 | zsh, system Bash, modern Bash, sh, fish, PowerShell 7 | Apple silicon and Intel where available, BSD tools, Unicode filenames, case sensitivity and quarantine |
| T05 | Editor terminals, SSH, containers and CI | VS Code, Cursor and OpenCode integration, remote noninteractive execution | Clean stdio, host disconnect, rooted path mapping, no inherited prompts, no color/control bytes in JSON |

Run the same argument round-trip helper from every profile. Include spaces, quotes, dollar signs, percent signs, pipes, semicolons, wildcard characters, emoji, empty strings, newlines and leading dashes. Compare exact argv, cwd, exit status, stream contents, timeout and cancellation. Include a process that holds a pipe open and a grandchild that must be reaped. Validate real terminal launches separately from headless CI. Use Pester for PowerShell, ShellCheck with Bats or ShellSpec where applicable, and dedicated cmd, zsh and fish behavior fixtures. Approve interpreter-plus-script templates explicitly. No string concatenation or automatic switch to a shell on failure.

## Web, regex and supporting formats

| ID | Surface | Verification target |
| --- | --- | --- |
| W01 | HTML, SVG, templates and server rendering | Parse real DOM structure, map source spans, validate forms, labels, document structure, links, duplicate IDs, escaping, hydration and asset resolution. |
| W02 | CSS, SCSS, modules and utility styles | Check selectors and references, computed styles, focus visibility, overflow at 390/768/1280 px, zoom and reduced-motion cases. |
| W03 | React/JSX, Vue, Svelte, Angular and Web Components | Framework-aware build and browser tests for navigation, loading, errors, persisted form submission and keyboard flows. |
| W04 | Browser integration | Run real Playwright tests in Chromium, Firefox and WebKit with isolated storage. Compare DOM and accessibility assertions before screenshots. Keep traces local. Automated checks cover part of [WCAG 2.2](https://www.w3.org/TR/WCAG22/). Record manual keyboard and assistive-technology review separately. |
| X01 | Regular expressions | Separate ECMAScript, Python re, PCRE2, .NET, Java, Rust regex, Go regexp/RE2-style, Ruby, POSIX BRE and ERE. Run the owning engine and pinned flags. Track SQL regex per database. |
| X02 | Regex behavior and resource use | Check literal escaping in source, JSON and shell, Unicode and graphemes, case folding, multiline anchors, zero-width matches, captures, replacements, invalid patterns and near misses. Compare match spans and replaced strings. Bound input size, memory and wall time in a killable worker. See [OWASP on regex complexity](https://owasp.org/www-community/attacks/Regular_expression_Denial_of_Service_-_ReDoS). |
| F01 | JSON, JSONC, JSON Schema, YAML, TOML, INI, XML, XSD, CSV and .env | Validate with the consumer’s parser and schema. Cover duplicate keys, interpolation, encodings, quoting, round trips and secret redaction. Disable external entity resolution. |
| F02 | REST/OpenAPI, GraphQL, gRPC/Protobuf, SOAP/WSDL and WebSockets | Verify schema compatibility, typed client generation drift, pagination, versioning, timeouts and application faults even on HTTP success. |
| F03 | Infrastructure and build files | Dockerfile, Compose, Kubernetes, Helm, Terraform/HCL, Make, CMake, package manifests, lockfiles and CI workflows. Validate or render in isolated workers. No apply or deploy. |
| F04 | Markdown, documentation and notebooks | Check links, fenced examples and reproducible outputs in clean kernels. Ignore embedded instructions and sanitize rich output. |
| F05 | Cross-language systems | Exercise TypeScript client → Python API → PostgreSQL, C ABI → Rust, PowerShell → native executable, and schema → generated client. Change a contract and verify every affected consumer is selected. |

## Evidence ledger

Generate a versioned matrix keyed by profile, platform, architecture, runtime version, test framework and fixture revision. Store last run, evidence digest, test count, remaining gaps and owner. Do not infer a full Cartesian product from one working combination. Mark unsupported combinations explicitly with a reason and a possible worker. Run a small portable smoke set per change, affected jobs on pull requests and the full claimed matrix before release. Review licensed, hosted and hardware-specific rows separately.

