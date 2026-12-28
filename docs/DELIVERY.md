# Testing and delivery

Open a pull request against `main`. GitHub Actions runs the client regressions, Rust checks, live local MCP tests, adapter matrix, container smoke test, Windows GNU checks and disposable database tests. The `required checks` job fails on any failed, cancelled or skipped dependency. Review the adapter reports for unavailable optional runtimes. Use the manual scale input for larger performance checks. Hosted model calls stay outside CI.

Run these checks locally with the pinned Rust toolchain, rustfmt, Clippy, Python 3.12 and Node 22. On Windows use the executable with the `.exe` suffix.

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
cargo test --locked --workspace --all-features
cargo build --locked --release
node --test tests/compact_reads.mjs tests/retry_loop.mjs tests/opencode_v2.mjs tests/opencode_scoped.mjs
python tests/test_scoped_repairs.py target/release/slopgate
node tests/scoped_roundtrip.mjs target/release/slopgate
```

The round trip uses a disposable Python project and a real MCP server. It checks the number of startup calls, a rejected write, an explicit linked retry, saved-file verification and invalidation after a contract change. These tests measure tool behavior. They cannot predict hosted model accuracy or latency.

In the separately prepared NIM benchmark environment, the default direct trial now skips preloaded hints. Audit that run using the `known` mode. Use `--outline` or `--navigation` for the prior variants. Compare repeated read requests, prefill bytes, total input, median time and independently graded saves. Keep interrupted attempts in the report. The [previous measurements](benchmarks/nim-navigation-20261227/README.md) predate this change.

## Release a reviewed revision

Update the package version and lockfile together. After merge, push a tag matching `v<version>` on the reviewed commit. The tag runs the full suite again. Each OS self-tests its release executable and packages it with the scoped client and commit ID. Only the release job can write to GitHub. It creates a **draft** with three platform archives and SHA-256 checksums after all checks pass. Verify the tag, archives, notices and signing requirements before publishing. The private candidate packages are unsigned. Historical RC2 bundles and ledgers remain tied to their original inputs.
