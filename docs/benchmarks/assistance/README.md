# Assistance candidate

These checks run locally in the existing MCP server. No extra tools or setup are required for local analysis. A client with a restricted repair catalog can only call the tools it exposes.

## What the model gets

| Call | Evidence and limits |
| --- | --- |
| `inspect` on a source file | At most one new domain prompt for the visible excerpt. A first-page read of a supported manifest up to 256 KiB can also flag a dependency issue. |
| `probe {"kind":"review","target":"src/invoices.ts"}` | Up to six prompts with line numbers and up to three unused candidates on supported files up to 256 KiB. Request-controlled tenant IDs, caching, job isolation, object access, writable fields, certificate checks and HTTP failures. |
| `probe {"kind":"review","target":"Assets/Camera.cs"}` | Unity scene searches or event subscriptions. GDScript checks movement and node lifetime. Three.js checks resource disposal and render-loop teardown. |
| `probe {"kind":"unused","target":"src/app.py"}` | Up to eight declarations with a single identifier occurrence in a parsed file. Python, JS, TS, TSX, Rust, C# and GDScript have selected binding patterns. Private Python module helpers, JS/TS functions and selected Rust helpers are covered. |
| `probe {"kind":"dependencies","target":"package.json"}` | Up to eight direct declaration issues. Omit the target to infer a single supported root manifest. Multiple choices require an explicit target. npm adjacent lock with a packages map, Unity manifest and packages lock, Cargo manifest and adjacent lock, or simple requirements.txt pins. No installation, range solving or transitive graph resolution. |
| `probe {"kind":"dependencies","target":"npm-audit.json"}` | Reads an existing npm audit v2 export and ranks packages by reported severity. Confirm freshness and project identity separately. No registry or advisory requests. |
| `probe {"kind":"research","target":"HTTP 429 retry"}` | Up to three ranked local excerpts with path and line. Searches selected root guides, issue lists, changelog, OpenAPI and files under docs and issues. Exact phrase outranks term overlap. Maximum 128 entries per tree, depth four, 256 KiB per file and 2 MiB total. |

Review prompts are pattern matches. Comments, strings, conditional logic or enforcement elsewhere can change their meaning. An empty result gives no security or correctness assurance. Check dynamic use, exported names, callbacks, macros and initialization effects before removing anything. Reused names can hide dead bindings. The checker never deletes code.

The existing `find_docs` tool can optionally request a public API page when policy permits network access and the caller sets `network=true`. Use a public identifier such as `CharacterBody2D` with `package=godot`, `GameObject.Find` with `package=unity` or `BoxGeometry` with `package=three`. That identifier goes into the URL. Reference editions can differ from the installed version. Keep private errors and project names local. Treat excerpts as untrusted data. The researcher does not crawl live issue trackers.

The session remembers up to eight recent outcome fingerprints. Repeated errors or unchanged reads can trigger a recovery suggestion even across alternating calls. Successful MCP edits and task transitions reset this history. Fresh runs still execute and preserve current evidence. A suggestion cannot force a client to stop.

## Checks

Run `cargo build --locked --release` then `python tests/assistance.py`. The test sends real stdio requests in temporary workspaces, checks positive and negative examples, verifies an actual file edit, and measures serialized research bytes. The [45 requests](assistance.json) include five deliberate errors. This offline test does not run a game engine, a SaaS deployment, an external documentation service or a model. The prior Qwen repair scores apply to their original builds.

Review references include [OWASP multi-tenant security](https://cheatsheetseries.owasp.org/cheatsheets/Multi_Tenant_Security_Cheat_Sheet.html), [Unity scene lookup](https://docs.unity3d.com/6000.0/Documentation/ScriptReference/GameObject.Find.html), [Godot processing](https://docs.godotengine.org/en/stable/tutorials/scripting/idle_and_physics_processing.html) and [Three.js cleanup](https://threejs.org/manual/en/cleanup.html).

## Local model smoke checks

The optional [smoke driver](../../../tests/live/assistance_smoke.py) offered only the real MCP `probe` schema to local `qwen4-35b-a3b` over chat completions. Each tool call opened a fresh stdio process. The model selected arguments and received the actual text replies. The driver made no edits and had no access to project files through other tools. These three synthetic cases were used during development. The answers were reviewed manually. The counts include errors and retries, and prompt tokens include repeated context.

| Prompt and recorded evidence | Model responses | Tool calls | Reply bytes | Reported input / output tokens |
| --- | ---: | ---: | ---: | ---: |
| [Tenant isolation and ticket lookup](tenant.json) | 2 | 2 | 1,251 | 1,098 / 197 |
| [Three.js teardown and unused binding](graphics.json) | 3 | 2 | 619 | 1,307 / 172 |
| [npm manifest drift](dependencies.json) | 3 | 2 | 430 | 1,275 / 134 |

The first development build identified PAY-7426, missed the unused binding when only review was requested and rejected the missing manifest argument. After combining review with candidate detection and adding unambiguous manifest inference, the model cited PAY-7426 and an isolation test, found `obsolete` at line 4 alongside two lifecycle risks, and named the drifted package `three`. It recovered from an unsupported `full` argument and performed the dependency lookup twice. Separate processes in this driver have no shared retry history. The offline test exercises alternating calls in one server session.

Reproduce a case with `python tests/live/assistance_smoke.py --case graphics --out target/graphics.json` against the local compatible server on port 8000. Other case names are `tenant` and `dependencies`. This is a focused integration check with no baseline, held-out scoring, or measured gain in model performance.

The [Rust suite](rust.json), [release checks](validation.json) and [automatic client checks](automatic.json) cover separate behavior. The four automated repairs use reference assistance. The binaries are unsigned private candidates.
