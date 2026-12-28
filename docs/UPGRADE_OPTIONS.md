# SlopGate upgrade options

## MCP connections

Standard input and output remain the default. For an HTTP session on the local machine, start the server with `slopgate serve --http 127.0.0.1:8080`. Send a JSON-RPC initialize request by POST to `http://127.0.0.1:8080/mcp` with `Content-Type: application/json`. Reuse the returned `Mcp-Session-Id` header. DELETE on the same endpoint closes that session. Idle sessions expire after 30 minutes.

Set `SLOPGATE_HTTP_TOKEN` to require bearer authentication. The server requires this variable for non-loopback binds. The listener uses plain HTTP. Keep it on a trusted interface and terminate TLS at a trusted proxy for remote access. Set `SLOPGATE_HTTP_ORIGIN` for one additional exact HTTPS origin.

For progress, send `Accept: text/event-stream` and include a `_meta.progressToken` in the request parameters. Events arrive during the POST response. There is no standalone GET stream. Resource subscriptions report changes from operations in the current session. Refresh resources explicitly after edits by another client.

* `resources/list` exposes current task, open findings, policy summary and repository map. Use `slopgate://logs/{id}` for individual logs.
* `prompts/list` provides Python repair, strict refactoring, API troubleshooting and capability audit workflows.
* `SLOPGATE_PROFILE=minimal` selects a compact menu with stack hints. Consult `supported_probes` before selecting a probe for a file.
* `SLOPGATE_RESPECT_GITIGNORE=1` enables ignore-file filtering. Reopen the server after changing environment options.

## Edits and log searches

Start a task with the intended paths in scope, including new paths and rename destinations. Supply the current hash from inspection for each existing file. These examples show the edit fields to include in a `patch_exact` request. Replace the example hashes before use.

| Intent | Edit fields |
| --- | --- |
| Create an absent file | `{"path":"tests/test_total.py","operation":"create","content":"def test_total():\n    assert total([]) == 0\n"}` |
| Delete | `{"path":"old.py","operation":"delete","expected_hash":"<hash>"}` |
| Rename | `{"path":"old.py","operation":"rename","to":"new.py","expected_hash":"<hash>"}` |
| Replace two spans | `{"path":"total.py","expected_hash":"<hash>","hunks":[{"search":"count = 1","replace":"count = 0"},{"search":"return sum","replace":"return count"}]}` |

Add other edits to the top-level `also` array. Set `dry_run` to true on the request for a bounded diff and static review. Omit execution options during preview. A preview does not reserve the file version.

For `read_log`, choose `contains` for literal text or `grep` for a bounded regular expression. Set `context` to include up to ten adjacent lines. Use `tail` for the last 1–200 lines. Omit pagination offsets in search mode.

## Operator policy

Set `SLOPGATE_POLICY` to a trusted policy file outside the project for command patterns, checker selection, sandbox settings or custom retention. Merge the following fields into a complete policy. Review the exact runner paths and allowed suite commands for your environment.

```json
{
  "max_logs": 256,
  "max_age_days": 30,
  "max_originals_bytes": 536870912,
  "mutation_budget": 8,
  "allow_patterns": [
    {
      "prefix": ["python", "-m", "pytest"],
      "cwd": ".",
      "flags": ["-k", "-q", "-x", "--maxfail=1", "--tb=short"],
      "test_dir": "tests"
    }
  ]
}
```

Patterns authorize focused diagnostic runs. Keep the exact final suite argv in `required_suites` and include it in `allowed_commands` when that list is configured. The mutation budget allows up to 64 probes per edit. Retention runs on task completion or with `slopgate gc`. Active task references take priority over limits. Changes to the policy fingerprint may require starting a new task after upgrading.

Set `native_checkers` to a list drawn from `tsc`, `mypy`, `pyright`, `go` and `cargo`. Install the tools and permit their binaries and invocations in the execution policy.

On Linux, `"runner_backend": "bubblewrap"` selects an offline, disposable project copy using `/usr/bin/bwrap`. This requires namespace support and compatible system runtimes. Project writes in that copy are discarded. Adversarial execution fails closed without a sandbox. Qualify the backend on the intended host before using it for untrusted work.

## Paired measurements

The Python harness in `tests/live/paired/ablations.py` accepts a JSON manifest, `--binary` and a new `--out` directory. Provide trusted driver and isolated grader command arrays in `driver` and `grader`, a `timeout_seconds` limit, `development_repositories` and held-out `cases`. Each case supplies a unique `id`, `repository`, a `files` map of relative paths to text, `prompt` and `begin` with fixed `required_suites`.

Both programs read JSON from stdin and write JSON to stdout. The driver receives `root`, `prompt`, `seed`, `server`, `env` and `begin`. It must apply the supplied environment and task arguments and return measured integer `billed_tokens`. The grader receives `root` and `case` and returns a boolean `passed`. Run these programs in a trusted, isolated environment. The harness creates temporary directories and relies on the operator for process isolation.

The default schedule uses three seeds and shuffles the full configuration and four single-feature omissions for each pair. The arm name identifies the omitted feature. The harness writes individual trials to `trials.jsonl` and mean pass rates, billed tokens, elapsed seconds and paired differences to `summary.json`.
