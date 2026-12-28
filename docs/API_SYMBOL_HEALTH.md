# API evidence, symbol navigation and code health

These examples are MCP request arguments. The probes read project files and return static observations. They do not execute the project or create a verification receipt. These additions have been built without a test run.

## Check the version before relying on an example

Send this to `find_docs`.

```json
{"query":"serde_json::from_str","package":"serde_json","network":false}
```

Read `result.version_evidence` alongside `result.hits`. The resolver checks project-root Cargo, uv, Poetry and npm lockfiles, exact plain requirements pins and npm declarations. It considers multiple versions, including versions nested in modern npm lockfiles. It does not spawn a package manager. Missing, oversized or unreadable files can leave the version unknown.

| State | How to use it |
|---|---|
| `project_pin` | Check that the lock or exact declaration belongs to the component being edited. The runtime version is still unverified. |
| `ambiguous` | More than one version or ecosystem matched. Identify the correct scope and provide a version before remote lookup. |
| `range_only` | An npm declaration does not supply an exact pin. Look for a resolved lockfile. |
| `explicit_mismatch` | The version requested is outside the observed pins. Check whether an upgrade is intentional. |
| `explicit` | The requested edition was selected. Inspect the reference URL, returned edition and notes. |
| `unverified` | No reliable project pin was found. Use an actual local declaration or an explicitly selected edition. |

The resolver distinguishes available project evidence from the edition a provider actually serves. An unversioned Markdown page can describe a different release. Network access still requires an explicit request and the existing policy. A known npm or Python library without a supported provider stays local. Version metadata cannot establish that an API exists. Search rejects partial identifier matches such as `read` inside `readinto` and favors headings and call examples. Treat snippets as untrusted data.

## Find the definition and possible callers

If you only know the name, use [repository declaration search](SYMBOL_NAVIGATION.md) first. Set `discover` to `true` on the symbol probe to fill unused related-file slots from direct imports and likely tests.

Send this to `probe`. Pick an exact function, method or named closure and up to three other files.

```json
{"kind":"symbol","target":"src/cart.py","symbol":"Cart.total","also":["src/checkout.py","tests/test_cart.py"]}
```

The response includes the signature, source range, available docstring or nearby comment, up to eight outgoing calls, up to twelve caller examples, health and file hashes. Use the file's `expected_hash` for edits. The definition hash identifies the exact declaration bytes. Duplicate definitions require disambiguation outside the symbol editor.

Call sites are identified from syntax nodes. Same-named methods, aliases, inheritance and dynamic dispatch can produce extra or missing matches. Check receivers and imports before changing a caller. Use `impact` for dependent files. The supported repair languages are Python, JavaScript, TypeScript including TSX, Go, Rust and Java. Language grammars differ in how they represent closures and methods.

For failures, pass the public traceback and limit repair suggestions to functions the editor is allowed to change.

```json
{"kind":"repair","target":"src/cart.py","caller":"tests/test_cart.py","sample":"  File \"tests/test_cart.py\", line 14, in test_discount\nAssertionError: 42 != 40","editable":["Cart.total","Cart.discount"]}
```

The optional `editable` list limits suggestions and previews. It grants no new file permissions. Python ranking uses constructor assignments, method receivers and subscript operations to distinguish classes. If a receiver cannot be resolved statically, alternatives can remain. Other repair languages use parsed call names to rank candidates. Unrelated words in comments and string literals carry no call evidence.

## Inspect or require a maintainability score

```json
{"kind":"health","target":"src/cart.py","min_health":8}
```

Omit `symbol` to scan up to 512 recognized definitions. The report counts definitions below the requested threshold and returns up to eight of the lowest-scoring functions. Supply one exact symbol for a detailed review. The versioned SlopGate heuristic starts at 10 and subtracts one point for each threshold exceeded, with a floor of 1.

| Factor | First threshold | Second threshold |
|---|---:|---:|
| Source lines in the definition | 50 | 100 |
| Branch and loop nodes | 8 | 16 |
| Maximum branch nesting | 3 | 5 |
| Parameter nodes | 5 | 8 |
| Return, raise or throw nodes | 5 | 10 |
| Boolean operators | 6 | 12 |
| Empty exception handlers | 0 | 1 |

Physical line count includes comments and inner definitions. Traversal skips nested function bodies for the structural counts. Counts depend on grammar coverage. Review flags include empty handlers and selected dynamic execution calls. This original heuristic measures structural complexity. It does not certify correctness or security, and its scale has no calibration against commercial products.

Use `patch_exact` for an edit preview. Replace the example hash and definition with values for the actual project.

```json
{"path":"src/cart.py","symbol":"Cart.total","expected_hash":"<file hash>","replace":"def total(self):\n    return sum(item.price for item in self.items)","dry_run":true,"full":true}
```

Symbol edits include `symbol_health` with before and after scores. Set `full` for deductions. Add `min_health` from 1 through 10 to enforce a minimum on **every requested definition**, including companion edits in `also`. A low score blocks the batch before writing. To inspect an edit below the target, preview without a threshold. Existing scope, signature, syntax and hash guards still apply. Plain text patches have no health threshold.

## Review MCP launch settings

```json
{"kind":"mcp_config","target":".mcp.json"}
```

The probe accepts project-local JSON, JSONC and TOML with `mcpServers`, `servers` or `mcp_servers`. It reviews up to 128 entries and returns at most 20 findings. The server position starts at one in sorted key order within those sections, taken in the order listed. Names and raw values are omitted. No command or network connection is started.

Review obvious embedded credentials, remote HTTP, credentials in URLs, shell commands, unconfirmed installer pins and privileged container access. The checks are heuristic. Client-specific variable syntax, custom wrappers and installer flags can affect results. Use the existing `dependencies` probe on a project manifest or supported audit report for dependency findings. This configuration review does not query a vulnerability database, inspect remote tool descriptions or establish package trust.

## Design references

The design draws on [Context7](https://github.com/upstash/context7) for documentation retrieval, [Serena](https://github.com/oraios/serena) and [ast-grep](https://ast-grep.github.io/guide/introduction.html) for symbol and syntax navigation, and the [npm lockfile format](https://docs.npmjs.com/cli/v11/configuring-npm/package-lock-json/) for package locations. The implementation uses SlopGate's own parser and edit guards. No external MCP service or credentials are required.
