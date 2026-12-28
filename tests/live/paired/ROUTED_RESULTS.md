# Qwen4 paired comparison, 20 December 2026

The revised adapter cut MCP-arm tokens by **56.6%** and elapsed attempt time by **48.1%** on the 107 matched tasks. Its extra cost relative to the revised plain arm was **1.1% in tokens** and **2.6% in time**. It made 33 automatic SlopGate calls with zero errors. The previous optional menu led to 76 calls with 14 errors. The benchmark harness and SlopGate both changed. Other MCP hosts will need equivalent routing to see similar savings.

| 107-case replay | Previous plain | Previous MCP | Revised plain | Revised MCP |
|---|---:|---:|---:|---:|
| Passes under each run's protocol | 54 | 58 | 83 | 85 |
| Passes applying the old literal rule | 54 | 58 | 59 | 61 |
| Model requests | 114 | 179 | 121 | 121 |
| Input plus output tokens | 59,389 | 147,143 | 63,191 | 63,910 |
| Attempt time in minutes | 31.5 | 53.9 | 27.2 | 27.9 |
| Truncated attempts | 8 | 9 | 2 | 2 |
| SlopGate calls | 0 | 76 | 0 | 33 |

The original and revised runs match by case ID, user prompt, reference, task files, native tools and order. Both use the same local Qwen4 model, server, seed and temperature. The system instructions, response limits, three automatic routes, syntax feedback and bounded retries changed. The timings include setup, tools and grading per attempt. They exclude study preflight. These are small adapted subsets.

## What helped

The fairest direct MCP comparison uses the two revised arms. Three paired outcomes improved and one regressed on replay. Two improved on the fresh set, with no losses. The samples are too small to establish a consistent accuracy improvement. BFCL, retail and literal prediction received no MCP calls. Their identical outcomes on the two arms reflect the shared protocol.

| Task | Replay plain | Replay MCP | Fresh plain | Fresh MCP |
|---|---:|---:|---:|---:|
| Unity | 14/14 | 13/14 | 6/8 | 7/8 |
| Knockout | 5/6 | 6/6 | 2/4 | 2/4 |
| RepoBench | 0/11 | 2/11 | 0/4 | 1/4 |
| Aider Python | 0/6 | 0/6 | 0/4 | 0/4 |
| LiveCodeBench execution | 26/28 | 26/28 | 6/8 | 6/8 |
| BFCL | 36/40 | 36/40 | 7/8 | 7/8 |
| Retail | 2/2 | 2/2 | 2/2 | 2/2 |
| Combined | 83/107 | 85/107 | 23/38 | 25/38 |

The fresh set cost 26,519 plain and 26,808 MCP tokens over 649.7 and 658.2 seconds respectively. Early fresh attempts overlapped local Rust testing. Use the larger replay for cost comparisons. All 290 attempts across the two revised runs have usage records. Each run is separately archived with the inputs, scripts, control calls, responses and grades.

## Remaining issues

1. **Output contracts.** All 28 execution predictions in the revised MCP arm were parseable. Two had wrong values. Of the 26 correct values, 24 used the newly permitted explicit FINAL field. Applying the old direct rule to the same outputs gives 2/28. That difference accounts for most of the headline change. No evaluator searched the transcript for a matching answer.
2. **Repair.** Eight of ten Python submissions per arm passed a simple public check after at most one retry. None passed every private test. The same final source was produced by both arms on each exercise. A syntax-only check cannot address most of these errors.
3. **Use of evidence.** The knockout checker correctly classified all four fresh examples, yet Qwen responded WEAK for both detected cases. One replay Unity answer ignored a missing-script finding. Directly surface verified facts in the client and keep the model's own score separate.
4. **Environment.** Harbor 0.30.0 and SWE-bench 5.0.2 CLIs passed dependency and startup checks. Windows reports virtualization disabled and no hypervisor. WSL is absent. No Docker daemon, Linux sandbox, or resettable desktop VM is configured. The four external suites remain unscored. See [reproduction notes](README.md).

## Separate repair experiment

The ten original Aider submissions matched across arms, byte for byte. We assigned alternate test methods in definition order to a public diagnostic subset and a hidden subset. The reference implementations passed each partition and the unmodified suites. Nine original submissions failed a public check. Those nine got one more generation per arm with the same public failure output and prior source. The MCP arm also received up to three excerpts from the public tests through inspect. Both arms kept the tenth submission unchanged. The complete suite remained the final criterion.

| Follow-up measure | Plain | MCP excerpts |
|---|---:|---:|
| Public subset passed | 3/10 | 4/10 |
| Hidden subset passed | 4/10 | 2/10 |
| All tests passed | 2/10 | 1/10 |
| Extra model tokens | 10,624 | 11,724 |
| Attempt seconds | 334.6 | 316.2 |

Both repaired affine-cipher. Only plain repaired grade-school. Supplying additional test excerpts did not improve complete verification on this small sample. This experiment remains opt-in. Its scores and costs are excluded from both primary runs. Keep independent verification and prioritize the failing requirement over extra snippets in the next trial.
