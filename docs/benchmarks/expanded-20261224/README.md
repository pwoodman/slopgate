# Expanded current-build checks — 24 December 2026

The tested Windows executable was `target/release/slopgate.exe`, SHA-256 `44edb0c3486e147c6d84e03bf90b68ed860de0e42769365c9e910470bb5b8952` (RC2). These are different types of evidence and must not be combined into one pass rate. The live comparison used hosted free models; no locally hosted model or GPU was used. The source and conformance controls make no model calls.

## Conformance matrix

The prepared run used `target/matrix-env/Scripts/python.exe`, the documented matrix PATH and the locally prepared browsers. Of 152 planned checks, 128 passed, 6 failed and 18 were unverified. All 40 grammar checks and 25 of 30 native language checks passed; five native language checks lacked a runtime or isolated worker. Browser, protocol, regex and runner checks passed. Six shell interoperability checks failed with `KeyError 'text'` in the harness while reading structured content. This is an unresolved client/server or harness compatibility issue; these results do not establish which component is at fault. Two more shell checks lacked interpreters. Other unverified cases needed specific SQL services, syntax confirmation or a matched ABI toolchain.

The initial run with the ordinary Python environment had 108 passes, 9 failures and 35 unverified; dependencies and PATH differ, so it is not an independent replicate. Raw reports: `target/expanded-20261224-matrix-prepared.json` and `target/expanded-20261224-matrix.json`. The fixture uses small, deterministic examples, not model-authored changes or full application validation.

## Multilingual repository files

For the pinned SWE-bench Multilingual development partition, guarded reference-hunk edits passed on 214 of 216 issues; two had no eligible hunk. The complete-file comparison with Git and parser controls passed 193 of 216, with 21 requiring syntax review and two without eligible hunks. The 84 holdout issues were excluded. Raw reports: `target/expanded-20261224-corpus.json` and `target/expanded-20261224-parity.json`. These controls apply known edits, not model-generated solutions; no upstream projects were executed and no issue resolution is claimed.

## Hosted model repair pairs

Five existing synthetic Python stateful tasks were run in matched native and MCP arms using `kilo-free/upstage/solar-mini-4-5-free` through the hosted Kilo endpoint. The MCP used the current executable and the existing scoped interaction harness and plugin. The arms shared the same prompt and initial fixture; only MCP had the scoped public-test gate. Saved candidates were graded with the existing WASI judge against public and 12 reserved cases, with a narrow-edit check. These tasks were used in earlier development and are not a fresh holdout.

| Task | Native | MCP |
|---|---|---|
| ribbon_sink | Pass | Unchanged, fail |
| claim_desk | Pass | Unchanged, fail |
| dispatch_lane | Fail after edit | Pass |
| pair_meter | Fail after edit | Unchanged, fail |
| roster | Fail after edit | Pass |

Each arm passed 2/5. Native saved three independently incorrect candidates; MCP left three unchanged and saved two correct candidates. Median elapsed time was 8.11 seconds native and 21.76 seconds MCP. All ten Solar attempts reported zero cost. These five pairs are too few, familiar, and Python-only; they do not support general model-quality or speed claims. Detailed events, inputs, outputs and grades are under `target/repair-20261223-2344/expanded-20261224-solar/`.

One additional `kilo-free/liquid/lfm-3-1.7b:free` native attempt stopped at an output limit before saving a change; its paired MCP attempt was not launched. It is incomplete, not a scored pair. See `target/repair-20261223-2344/expanded-20261224-liquid/`.

The requested large multilingual live-model evaluation remains open: the large multilingual portions above are deterministic controls, while the live sample covers only five Python pairs with one model and an incomplete second-model attempt. A stronger study needs isolated multilingual execution environments, held-out tasks, a suitable matched native/MCP runner and independent graders. Preserve provider errors and incomplete pairs in the results.
