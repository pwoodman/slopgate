# Qwen4 and SlopGate, 20 December 2026

The corrected pilot finished in 86 minutes 33 seconds including preflight. The 107 pairs had identical initial messages, complete usage counts and no infrastructure failures. Seventeen responses hit the token limit. The first pilot stopped during pair 20 and is excluded. See [the protocol](README.md) for sampling and grading details. The private run archive is qwen4-paired-20261220-run4.zip at the project root.

| Adapted subset | Cases | Plain passes | MCP available passes | Attempted SlopGate |
|---|---:|---:|---:|---:|
| Unity | 14 | 12 | 13 | 12 |
| Knockout | 6 | 5 | 6 | 6 |
| RepoBench | 11 | 0 | 1 | 8 |
| Aider Python | 6 | 0 | 0 | 6 |
| LiveCodeBench execution | 28 | 0 | 0 | 14 |
| BFCL | 40 | 36 | 37 | 0 |
| Retail | 2 | 1 | 1 | 0 |

Five paired outcomes improved and one worsened with tools offered. Only six changed, so the apparent gain is uncertain. BFCL's extra pass came without a SlopGate invocation. Do not treat the pooled totals as a quality score. These samples have different tasks, minimum grading conditions and tool relevance. SWE-bench Verified, SWE-bench Pro, Terminal-Bench and OSWorld have staged task IDs only.

## Priorities before the next run

1. **Critical. Separate format compliance from answer correctness.** Both arms scored zero on the strict execution task. A post-run check using the same literal grader on only the last nonempty line found 16/28 correct without MCP and 6/28 with MCP. This exploratory rule changes the conclusion. Keep strict grades, predeclare a separate final-answer field and record truncation. Validate the output protocol on disjoint examples first.
2. **High. Filter tool choices by file type.** All 13 rejected lifecycle calls targeted Python. One syntax call targeted a prefab without a matching grammar. The pilot adapter offered all probe kinds. Test a file-aware adapter before changing the engine. On the 14 small Unity controls, lifecycle finding presence matched every label.
3. **High. Measure the cost of tool exposure.** Total prompt plus completion usage grew from 59,389 to 147,143 tokens. Attempt time grew from 1,892 to 3,232 seconds. The 76 SlopGate calls took about seven seconds in total. Compare a smaller task-specific menu against the same baseline and measure model time separately. No SlopGate calls occurred on 42 BFCL and retail pairs.
4. **High. Test a repair loop in isolation.** All six Aider exercises failed at least one check in both arms. On variable-length quantity, failures fell from 20 to 2 with MCP. On pig Latin they rose from 4 to 14. Add one matched retry using public feedback, hold independent acceptance tests back and include other languages before drawing broader conclusions.
5. **Medium. Repeat on fresh tasks.** Keep the six changed pairs for regression checks. Use fresh examples and repeated runs to estimate stability. Stage isolated repository and desktop workers before expanding coverage.

The post-run format check can be reproduced with cases.grade using the manifest case and the last stripped line of the recorded answer. The raw diagnostic CSV is in target/q4study/run4/format-check.csv outside the original archive.
