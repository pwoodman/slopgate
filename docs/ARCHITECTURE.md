# Architecture

The CLI and stdio server share one Rust engine. JSON-RPC occupies stdout. Human diagnostics use stderr. The complete result of each authorized command stays in the local log directory up to the policy quota.

## Change lifecycle

1. `begin_task` locks the project and captures task requirements, scope, policy and baseline fingerprints. Strict Python repair saves original text by digest for disposable replay. It includes dirty and untracked indexed files. It never resets a worktree.
2. `inspect` reads the requested file directly. Hashed cursors protect continuation. `repo_map` and `impact` reuse content-keyed declarations and a session graph. Every refresh still hashes files, including changes with unchanged timestamps. The disk cache has a version and checksum. A mismatch causes a rebuild. Persistent state is local and writable by the current user.
3. `patch_exact` checks scope, target path, expected bytes and uniqueness. Uniform CRLF files accept LF snippets returned by inspection. Batch edits stage all replacements first, record a recovery journal and recheck each file. Same-directory replacement is atomic per file. A batch has no filesystem transaction across files. Interrupted work blocks acceptance until reviewed and recovered. No lock can stop unrelated editors from writing in the final check-to-rename interval.
4. `run_smart` resolves an executable outside the project, checks policy and starts an argv process with a reduced environment. Windows starts suspended and assigns a kill-on-close job before resuming. Unix uses a process group. Command output is drained under limits. A single recognized assertion failure uses a short location and assertion excerpt. General failure previews preserve head and tail and share an 800-byte text budget. Command metadata and verification details add bytes. Redacted log pages allow further inspection.
5. `verify_slop` checks changed code, including edits missed by the declared scope, new test weaknesses and configured path-specific suites. A scope override creates a partial receipt. Stable positive results bind task, source, policy, exact command, runner hash, selected environment, output hashes and structured cases where available. Strict Python repair also checks two original-tree reproductions and up to four selected mutations on disposable copies. A static rule or surviving mutation can still be a false alarm.
6. `finish_task` recomputes freshness and requires a successful full gate and all current mandatory suites. The acceptance record references the accepted evidence. Static-only documentation tasks can complete without a native test when project policy permits.

## Analysis and trust

Embedded tree-sitter grammars supplement structural and lexical scans. Import resolution is approximate. Dynamic imports and unknown external dependencies require broader tests. Browser, database, terminal and compiler examples live in the conformance workers. Their evidence applies only to those examples.

HTTP documentation uses a bounded allowlist with explicit redirect checks. Returned content remains untrusted. Local process containment provides cancellation and resource cleanup. Project code executes with the user's filesystem permissions. A hostile project needs an external sandbox. See the [threat model](THREAT_MODEL.md) and [policy](POLICY.md).
