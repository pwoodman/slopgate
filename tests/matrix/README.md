# Running the conformance matrix

Run from the repository root after building the release. Use a fresh output path on every invocation. A default run exercises only local, synthetic examples. Optional downloads are explicit. Use temporary workers without production credentials. Some tests compile tiny programs and open loopback sockets. Tests never need a production database or a model API key.

## Quick check

```text
python tests/matrix/run.py --area protocol --case protocol --case cancellation --case pagination --case logs --case freshness --out target/stdio-check.json
python tests/installation.py
```

The runner accepts `--binary`, repeated `--area` and `--case` filters and `--workers 1` through `8`. A name can select multiple checks such as Bash argv and stdio. Unknown cases fail selection. Each result has an area, name, status and elapsed time. A run is usable only if `complete` is true and the row count matches `planned`. Exit 1 means a failure, 2 means a missing or unverified worker or invalid invocation. Only a complete all-pass selection returns zero. Do not drop incomplete attempts when comparing builds.

## Combined validation

Run `python tests/validate.py --out target/check-01` for the core offline suite or add `--quick` for only the self-test and five stdio cases. A new directory preserves previous attempts. Inspect `summary.json` for the executable digest, planned stages, elapsed times and completion flag. Detailed output stays in individual logs. Check the status as well as completion. A failed stage returns 1, an unavailable worker returns 2, and an interrupted run leaves an incomplete summary. Invalid arguments can also exit 2.

After setting up the required workers, select extensions individually or together. For example, on Windows with the indicated virtual environment and a trusted previous build, run

```text
python tests/validate.py --out target/check-02 --matrix --services --worker-python target/matrix-env/Scripts/python.exe --scale --previous target/backup-1833/slopgate.exe
```

The matrix and disposable services are separate stages. The combined runner retains missing checks in each stage even if a later service run verifies one. Scale creates up to 100,000 temporary files. The previous executable runs local synthetic repairs. Use only trusted binaries. Keep live models separate from these checks.

For a focused process-tree check, run `python tests/tree_timeout.py --out target/tree-check.json`. It launches one Python process and a sleeping descendant via the release MCP server. Each of the three attempts checks both processes while alive, waits for the command timeout and verifies both have stopped. This is separate from the Rust worker timeout test. Missing process records fail the check. The core suite runs it once.

## Extended setup

Use Python 3.12, Node, npm and a JDK. Install pytest into the Python that the MCP finds on PATH. The matrix runner itself can run in a separate environment. The direct Python dependencies are pinned. Use an isolated package cache or a lock of your own if transitive dependency reproducibility is required.

```text
python -m venv target/matrix-env
python -m pip install pytest
npm ci --prefix tests/matrix/postgres --ignore-scripts
python tests/matrix/jvm.py
```

On Windows use PowerShell from the checkout. The last three preparation commands are optional and download additional SDKs and tools for local tests. Allow several GiB. Use Windows x64 for the portable archive scripts. The checked-in hashes are verified before extraction. They do not install Windows database services. Other language workers look for compilers on PATH.

```powershell
$py = "target/matrix-env/Scripts/python.exe"
& $py -m pip install -r tests/matrix/requirements.txt
$env:PLAYWRIGHT_BROWSERS_PATH = "$PWD/target/pw"
& $py -m playwright install chromium firefox webkit
dotnet tool install PowerShell --version 7.4.7 --tool-path target/matrix-env/ps
& $py tests/matrix/portable.py
& $py tests/matrix/windows.py
```

Use a GNU or MSVC build environment appropriate for Rust. With a GNU-only developer environment set `RUSTUP_TOOLCHAIN` to the installed GNU toolchain and put its GCC ahead of conflicting linkers. For native regex probes on Windows, include the desired interpreters and Git utilities in the server PATH. Review paths before applying the example to a different host.

```powershell
$env:PATH = "$PWD/target/matrix-env/ps;$PWD/target/matrix-env/rubyinstaller-3.4.8-1-x64/bin;$PWD/target/matrix-env/Lib/site-packages/ziglang;$env:PATH;C:\Program Files\Git\usr\bin"
& $py tests/matrix/run.py --out target/native-local.json
& $py tests/matrix/local_db.py --out target/sql-local.json
```

On Linux and macOS, use `target/matrix-env/bin/python` for the following commands. Provide browser system dependencies on a fresh worker. The three-OS CI workflow lists the intended base tools.

```sh
py=target/matrix-env/bin/python
"$py" -m pip install -r tests/matrix/requirements.txt
"$py" -m playwright install chromium firefox webkit
"$py" tests/matrix/run.py --out target/native-local.json
```

## Boundaries

- Language tasks compare observable output below, at and above a threshold with a single guarded source change. Grammar tasks check digests, parser identity and available malformed controls. Neither is a broad correctness grade.
- The dedicated Windows database harness creates private clusters under `target` on random loopback ports, generates temporary credentials, tests temporary tables and shuts them down. The default matrix uses in-memory SQLite, DuckDB, H2 and optionally PGlite. WASM is labeled separately. The optional service path accepts only disposable local fixtures via the named `SG_FIXTURE_*` settings used in CI. A separately approved external worker is required for hosted SQL. No external workers are included or implicitly authorized.
- The browser tests use local HTML and a real HTTP handler. Terminal checks distinguish child arguments, shell-to-MCP execution and pseudoterminals. They do not open an interactive desktop.
- The notebook worker launches three local kernels on disposable harness-authored cells. It discards every saved output, checks execution counts and compares plain-text results. Run on an isolated host. The notebook transport can be unencrypted on loopback.
- Documentation and contract tests use fixed examples. SDK-dependent work stays unverified when prerequisites are missing. Never use these scripts to execute an untrusted repository.
- `python tests/latency.py --binary PATH --out target/latency-new.json` times persistent stdio. `python tests/scale.py --binary PATH --out target/scale-new.json` creates up to 100,000 temporary files. Run separately on an idle machine for performance comparisons.

See the [evidence report](../../docs/benchmarks/implementation/README.md) for the tested combinations.
