# Hosted retest and scoped diagnostic fix

The requested fresh before/after paired study did not complete. All three fresh model attempts stopped before model output:

| Stage | Model | Arm | Outcome |
|---|---|---|---|
| Before | Kilo `nvidia/nemotron-3.5-lightning:free` | native | HTTP 429 `provider.rate-limit`; zero model turns |
| Before | OpenCode `flint-v1.1-free` | MCP | HTTP 429 `provider.free-limit`; zero model turns |
| After | Kilo `liquid/lfm-3-1.7b:free` | MCP | HTTP 429 `provider.rate-limit`; zero model turns |

The Kilo catalog listed both selected models as free at the time of the attempt. OpenCode reported no authenticated integrations. These are provider failures, not repair failures, and there are no matched pairs or new model quality results. Raw local records are `target/repair-20261223-2344/fresh-nemotron-before/24-native`, `fresh-zen-before/24-mcp` and `fresh-liquid-after/25-mcp`.

## Evidence used for the change

A prior hosted Solar trace, `target/repair-20261223-2344/expanded-v2-solar/25-mcp/events.jsonl`, showed a syntax error in the second linked replacement. The server reported a candidate-file line, while the client showed source around the first requested edit. The model subsequently repeated malformed edits. The trace does not establish that the wrong nearby context caused the failure.

The scoped OpenCode plugin now maps a Python parser's candidate line to the submitted replacement, accounting for lines inserted or removed by preceding edits. When the line falls inside a submitted replacement, the feedback names that symbol, its original range and a short excerpt of the replacement. It does not attribute errors outside replacement ranges to an edit. No syntax error is accepted and no rejected file is written.

Two new tests cover shifted linked edits and unattributed errors. The first failed before the fix. After the fix, `node --test tests/opencode_scoped.mjs` passed 74/74, and `python tests/test_scoped_repairs.py target/release/slopgate.exe` passed its five real-server checks. The current plugin SHA-256 is `9856eb949a8440b8cf4c3b46ca5ebe8e34034ac78f39a6072977d120c06621cd`; the executable remains RC2. These checks establish diagnostic behavior and existing server guard behavior, not live-model improvement.

Finish the requested before/after comparison only when a free hosted endpoint is available again, preserving the failed attempts. Pin the model, executable, plugin version, fixture inputs, prompts and grading, and run fresh matched pairs in both arms. No local model or GPU was used.

## OVHcloud and LLM7 follow-up

The live OVH catalog listed `Olala-v1.0-mini-7A1B` and `Olala-v1.0-summarise` at zero input and output prices, with function calling and a published anonymous limit of two requests per minute per IP and model. Mini is described as coding-capable; summarise is specialized for summarization. One anonymous Mini test reached the hosted model but exhausted its 256-token output budget in reasoning before producing a tool call. Later Mini calibration received HTTP 429, including after a 70-second wait; the returned `Retry-After` value was `661691`, whose unit or practical interpretation was not independently verified.

The separate summarise model completed a hosted calibration with the `echo` function and `value=apple`. Its first MCP repair attempt connected to the RC2 server but received HTTP 429 before a model tool call. OpenCode emitted a retry event and scheduled a long retry; the experiment was stopped rather than waiting indefinitely. No pair was completed or scored. Local records: `target/repair-20261223-2344/ovh-free-before-summarise/25-mcp/`. A local rate-limiting forwarder sent synthetic requests to the fixed OVH HTTPS endpoint; it did not run a model locally. OpenCode's log also contained transport warnings for an unknown subscription method and progress tokens; the model never got far enough to determine whether these affect repair correctness.

LLM7 returned an anonymous response to a small direct test, but the response included a nonzero `estimated_cost`; the live model catalog did not identify a tool-capable `free` tier, and its website describes usage-based pricing. The request used no account credentials; this is insufficient evidence that a sustained tool-calling study is free. No LLM7 paired trial was run.

OpenCode may emit provider failures as `retry` events without a final `error` event. The catalog benchmark now records retry type, status and delay separately without logging the provider response body. `python tests/live/paired/test_catalog_provider.py` passed 2/2. The 74-test scoped plugin suite also passed again. The OVH and LLM7 outcomes do not establish any MCP repair score or improvement.

## Puter feasibility check

Puter's live OpenRouter catalog exposed `openrouter:~recursive/flint-latest:free` with tool support and zero listed input and output prices. An unauthenticated model request returned `Unauthorized`; listing the catalog did not require login. Puter requires a signed-in account for AI calls. Its user-pays system includes a free allowance but is not an unlimited-free guarantee, so the calibration selects only a model with the `:free` suffix, confirmed zero token prices and tool support, and disables provider fallback.

The prepared one-request calibration is `tests/live/paired/puter_calibrate.cjs`. It uses the Puter Node SDK and its browser-authentication flow, keeps the token in process memory, and writes only the model, tool-call outcome and usage to `target/puter-eval/calibration.json`. With Node 24+, install the SDK in the isolated target folder with `npm install --prefix target/puter-eval --ignore-scripts --no-audit --no-fund @heyputer/puter.js@2.6.5`, then run `node tests/live/paired/puter_calibrate.cjs --browser-login` and sign in. An auth token may alternatively be provided as `PUTER_AUTH_TOKEN` in the process environment; do not put it in a report or chat. The model calibration and paired benchmark remain unverified until sign-in and actual execution. The free-model-selection unit test is `node --test tests/live/paired/puter_calibrate.test.cjs`.
