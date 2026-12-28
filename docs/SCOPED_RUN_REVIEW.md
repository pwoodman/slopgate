# Scoped repair review for Qwen4 and OpenCode 2

This is a retrospective of the December 22 development panel. No tasks were rerun. The data comes from the archived [status summary](../dist/sg-iterate-20261222/STATUS.md), [v4 grades](../target/sg-iterate-20261222/v4/new/grades.json), [v5 attempts](../target/sg-iterate-20261222/v5/new/attempts.jsonl) and saved tool and verification logs under those run directories. These local artifacts are outside the source package. Keep raw prompts and logs private.

## Did SlopGate help?

| Workflow | Public passes | Full solves | Total tokens | Uncached tokens | Seconds |
|---|---:|---:|---:|---:|---:|
| OpenCode alone, repeat | 9/14 | 7/14 | 180,692 | 48,386 | 1,163.7 |
| Scoped v2 | 10/14 | 8/14 | 80,191 | 74,128 | 1,242.1 |
| Scoped v3 | 10/14 | 8/14 | 90,460 | 63,549 | 1,491.6 |
| Scoped v4 | 7/14 | 6/14 | 110,632 | 71,521 | 1,588.7 |

V4 saved about 39% of total tokens but used about 48% more uncached tokens and took 37% longer than the repeat control. V2 and v3 each gained one full solve over the control. With a single seed, a small reused panel and simultaneous changes to tools, prompts and verification, this does not establish a reliable increase in correctness. None of the completed revisions met the combined goal.

V5 stopped after four completed attempts. Both arms passed three public checks on those four tasks. V5 saved about 60% of total tokens and 33% of wall time on this subset. There is no final v5 full-solve score. An incomplete fifth directory is not an attempt result. The interruption record takes precedence over the planned evaluation described in the development change log.

## What the transcripts show

- **V4 lost five tasks before a save.** Four repeatedly selected declaration lines. Each received the same generic range rejection three times. The fifth submitted 58 lines across two bodies, hit a function boundary rejection, repeated the request and exhausted the output budget. The study allowed 1,024 output tokens per request and 1,800 per task.
- **Three other v4 submissions failed after saving.** One had invalid indentation. Another added a branch over a single header line, leaving the original computation reachable. Three attempts repeated the same division error. The third passed the public suite and failed reserved grading. No v4 task recovered from failed public verification to a public pass.
- **V5 traded addressing errors for broad edits.** Three of the four completed attempts selected either zero or a declaration in their first call. On the failed cache repair, the first submission replaced all three methods. A later guard removed a comparison error but still inspected the incoming entry's state. Reordering a lookup structure did not change the timestamp read by membership. The same public assertion failed twice. This is a state dependency problem that syntactically valid patches can miss.
- **The verifier had more context than the model used.** The archived repair probe linked the failing assertion and a passing assertion to the same method. The plugin displayed raw files, a duplicate line index, and generic suggestions while omitting those structured links. Runtime traces also used upstream line numbers that could differ from the editable excerpt.

## Design and evaluation

The [scoped workflow](SCOPED_REPAIR.md) exposes the numbered source once, highlights caller contracts, removes whole-body shortcuts and requires an explicit exception for large edits. Project-defined reference behavior supplies the expected state for generated checks. The code does not use task IDs, reserved examples, upstream patches or grader output to select an edit.

### Compatibility with the archived runner

Use the frozen plugin and binary for historical reproduction. The old launcher would reject the new protocol before grading. A new comparison needs a separately versioned integration with these checks.

1. The request gateway and action audit previously allowed only `submit_bodies`. Expect `patch_lines`, with `approve_large_refactor` only after a pending proposal and `verify_patch` only after unavailable verification. Keep the model's direct shell and native writes disabled. Keep the callback-only arm free of extra runtime tools.
2. The execution hook previously required `body_only`. Require the same fixed source path, current digest, and only the `scoped` payload and response formatting flag. Reject alternate write modes, arbitrary commands and changes outside the target. Record the pending proposal and verify its hash and contents on approval.
3. The delivery check previously searched for a verbatim unnumbered module. Compare every original line, including indentation and blank lines, after removing exactly one leading line label and separator from each displayed source row. Keep contract and caller text checks intact. Verify that the recorded context actually reached the model.
4. Preserve the existing public callback, expected test identities, reserved grading, time accounting, prompt and attempt limits. The full source, adapters and tool schemas must be pinned before inference. Do not resume a partially collected panel using a different protocol.

For a future comparison, freeze the plugin, binary, task selection, model settings and public adapters before collecting results. Keep the control's access to public contracts equivalent. Measure full solves, time, uncached and total tokens together. Track first-call range rejection, no-save rate, changed lines, repeated failure, recovery after a failed check, and public passes that fail independent grading. Separate the effect of line editing from the effect of adding executable contracts. Keep a fresh panel for the final comparison. These changes have no measured solve-rate result yet.
