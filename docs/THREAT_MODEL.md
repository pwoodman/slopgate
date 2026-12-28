# Threat model

Use local execution only for trusted projects. Build scripts, package tools, plugins and tests run as the current OS user. An executable allowlist alone cannot restrict an interpreter to safe programs. Use an externally controlled environment and a separate independent grader for untrusted code.

## Defensive controls

- Resolve project paths, reject parent escapes, links and protected metadata for edits. Validate the expected content digest, unique span, mode and size. Recheck staged files before replacing them.
- Enforce argv execution, optional exact invocation restrictions and workspace policy limits. The internal Git wrapper uses a resolved Git outside the project and disables filesystem monitor hooks. A malicious Git installation, external filter, runtime plugin or user environment remains outside this guarantee.
- Start Windows children suspended and require job assignment before running them. Unix uses a process group. Timeouts, cancellation and truncated required output cannot produce valid evidence.
- Bind receipts to state and confirm stored digests and relevant command context again at acceptance. A stored success string or a partial static check cannot satisfy a required test.
- Limit remote probes and documentation requests by policy. Treat code, tool output, HTML and documents as data.
- Redact previews and log pages before returning them. Keep originals, raw logs and recovery material local. Redaction is heuristic. Protect the workspace, its backups and output directories as sensitive data.

## Limits

Local locks and hashes address accidental changes and ordinary tool misuse. A process with the same permissions can replace files, rewrite state, print deceptive results or race a check. Network access and filesystem isolation are not enforced by a job object or process group. Adversarial mode refuses execution without an isolated worker. Use credentials and billing limits outside any mutable project. Prefer a disposable machine with no ambient credentials.

Current local tests and independent controls are listed in the [implementation report](IMPLEMENTATION_STATUS.md). A passing test covers only the observed version, input, runner and selection.

## External behavior verifiers

Private tests live outside the project. Disposable copies contain the selected
test and indexed project inputs. The result exposes summary hashes and outcomes.
The verifier and project share local execution privileges. A local client with
filesystem access could inspect the policy or copies. Malicious project code
can interfere with tests. Use a separate trusted runner for hostile inputs.
The gate rejects adversarial mode without external isolation. Local evidence
digests detect changes but do not authenticate a hostile machine.
