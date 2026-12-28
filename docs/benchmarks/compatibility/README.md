# Compatibility and completion trial, 20 December 2026

**Private Windows x64 candidate.** The build passed the selected release checks.
Do not rely on one example for acceptance. The independent grader found 30 false
approvals in a deliberately narrow stress test.

## Completion evidence

[Five runtimes](completion.json) each rejected a missing dependency or symbol,
an unchanged implementation and a passing test that already passed on the
original. Neither combined verification nor a subsequent direct finish produced
a receipt. Python, Node, Go, Cargo and Java were exercised. The four additional
[Node replay controls](replay.json) rejected skips, crashes, changed identities
and unstable failures.

[Paired gate trial](paired-gate.json) used 15 small integer transformations in
both Python and JavaScript. For each, a correct implementation and a plausible
incorrect expression agree on the visible example. A separate process in a fresh
directory checked the fixed second example after the first receipt decision.

| Checks available | Correct accepted | Incorrect accepted |
| --- | ---: | ---: |
| Native tests, one example | 30/30 | 30/30 |
| Strict gate, same example | 30/30 | 30/30 |
| Strict gate, both examples | 30/30 | 0/30 |

The second example was deliberately selected to distinguish the two formulas.
The suite supplies the extra information. This does not measure an improvement
over running both examples natively. The observed failure rate cannot be
extrapolated to real projects. Require independently maintained acceptance
tests. Reproduce with tests/paired_gate.py and tests/completion_controls.py,
each with --binary EXE --out NEW.json. See the [proposed tools](../../PRIORITIES.md).

## Paired model review

Each model answered the same 30 binary questions twice, once with source alone
and once with the local review result. The 15 positive and 15 negative snippets
span JS, TS, Python, C#, GDScript and Rust. Questions and labels were fixed in
tests/paired_review.py before inference. Labels were withheld from both prompts.
The driver alternated order, constrained answers to YES or NO and set temperature
zero. A single developer-authored trial on synthetic snippets cannot establish
general improvement. The cases target supported rules. No external evaluation,
autonomous tool selection, project repair or game runtime was involved.

| Local model | Plain correct | Assisted correct | Plain / assisted input tokens |
| --- | ---: | ---: | ---: |
| [Qwen 4 35B A3B UB-Q4_K_XL](qwen4.json) | 23/30 | 25/30 | 2098 / 4325 |
| [Qwen2.5 Coder 0.5B Instruct Q4_K_M](qwen-small.json) | 14/30 | 14/30 | 2211 / 4408 |

Qwen 4 gained five correct decisions and lost three on tenant selection,
event teardown and certificate settings. Both arms correctly dismissed all
15 negative examples. The smaller model missed every positive in both arms.
Keep hints optional. Track missed issues as well as total accuracy.

Reproduce with a local llama.cpp server (b13418, CPU, one slot, context 2048)
and python tests/paired_review.py --port PORT --binary EXE --out NEW.json.
The small model was downloaded from Qwen's Qwen2.5-Coder-0.5B-Instruct-GGUF
repository at ebb2015119c907b064c512bf053e945850b5875f. Its SHA-256 was
1d9614638d18024d0fbb36575a15f1302a3adf044df10345688ec4f6e1c4ff32.

## Release and clients

[Client observations](clients.json) cover OpenCode connection and Codex tool
discovery using temporary settings. [Automated profiles](automatic.json) cover
12 simulated configurations and four reference-assisted repairs. Cursor and
Claude Code were simulated only. The new discovery fields and both empty
resource lists were checked against the release. The older 77a86b3936eb
archive returned method errors for those two calls.

[126 Rust tests](rust.json), [eight release checks](validation.json) and
[45 assistance calls](assistance.json) passed. The [ledger](ledger.json)
binds reports to this candidate. Use python install/bundle.py --compatibility
and python tests/bundle_smoke.py ARCHIVE. No global client updates are required
for the checks. The archive is unsigned and intended for local evaluation.
