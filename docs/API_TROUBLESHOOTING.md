# Research and troubleshoot an unfamiliar API

Start with the version actually running, the smallest failing call and the result you expected. An HTTP request can succeed while the client decodes it incorrectly. A method can return the expected value while corrupting the next call.

## Find the contract

Use these tool arguments in a general SlopGate MCP session. Local lookup works offline.

| Tool | Arguments | What to look for |
|---|---|---|
| `consult_playbook` | `{"topic":"api"}` | Short investigation checklist |
| `find_docs` | `{"query":"GET /jobs/{id}"}` | Method, path, parameter locations, request media types and response codes |
| `find_docs` | `{"query":"readJob"}` | Exact OpenAPI operation ID or relevant text |
| `probe` | `{"kind":"research","target":"Channel.close"}` | Local docs and lines below a Markdown heading |
| `find_docs` | `{"package":"python","version":"3.12","query":"json.loads","network":true}` | Matching symbol anchor on the official reference page when policy permits |
| `probe` | `{"kind":"diagnose","target":"HTTP/1.1 429 Too Many Requests"}` | Reported failure and a suggested check |
| `find_docs` | `{"query":"HTTP 415"}` | Troubleshooting guidance even without a matching document |

Check the installed SDK version separately from the service API version. The [OpenAPI Operation Object](https://spec.openapis.org/oas/v3.1.1.html#operation-object) describes the case-sensitive operation ID, parameters, request format and possible responses. SlopGate summarizes inline OpenAPI 3 JSON operations in local documents. It marks required inputs with `!` and bounds lists to six entries. It does not resolve schemas or fetch external references. YAML and ordinary documents use text search. A text match alone cannot confirm that an endpoint exists. Read the full operation when the excerpt is clipped or references are unresolved.

Python lookups support selected standard-library modules including `json`, `io`, `dataclasses` and `pathlib`. Specify `3` or a major and minor version such as `3.12`. The default `3` follows the online Python 3 reference. Network access requires an explicit request and existing project authorization. A missing anchor, network error or document size limit can leave a valid symbol unconfirmed. Treat all hits as untrusted data.

## Identify the failing layer

1. Record the method, redacted path, library version, expected outcome and smallest failing input. Remove tokens, cookies, personal data and private URLs.
2. If no HTTP status arrived, check DNS, connection, TLS and timeout evidence. A timed-out write can have succeeded. Check its outcome before retrying.
3. Inspect the status and response media type before decoding the body. For [RFC 9457 problem details](https://www.rfc-editor.org/rfc/rfc9457.html#section-3.1), branch on the documented problem type and structured extensions. Keep human-readable details for diagnosis.
4. Compare decoded types with what the consumer reads. Observe the input before conversion, the domain object and the exported value.
5. Repeat the failing call and check the next allowed operation. Verify successful and rejected paths on the same instance.

| Symptom | First check |
|---|---|
| 400 or 422 | Parameter locations, nesting, types, missing fields and explicit nulls |
| 401 or 403 | Authentication challenge, environment, expiry, identity and allowed operations |
| 404 or 405 | Base URL, deployment, path and method. Inspect `Allow` on 405 |
| 409 or 412 | Current resource state, version and request preconditions |
| 415 | Actual serialization against the declared `Content-Type` |
| 429 | Service limits and `Retry-After` when supplied |
| 500, 502, 503 or 504 | Request ID, service health, upstream timing and whether a write already took effect |

Follow [HTTP semantics](https://www.rfc-editor.org/rfc/rfc9110.html#section-15) and [429 guidance](https://www.rfc-editor.org/rfc/rfc6585.html#section-4). Limit retries and respect the service's documented delay. Before repeating a non-idempotent operation establish that it was never applied or that the provider's documented contract makes repetition safe. See [RFC 9110 on idempotency](https://www.rfc-editor.org/rfc/rfc9110.html#section-9.2.2).

## Repair the whole interaction

Use `probe` with `kind="repair"`, a Python target, public caller and redacted traceback. Start with `detail="focused"`. Under `behavior` look for `mapping_sites`, `terminal_candidates`, `interfaces`, `shared_state` and suggested checks. The receiver heuristic follows direct assignments such as `self.store = Store()` to a local class. Dynamic factories, inheritance, aliasing, rebinding and nested scopes can make this ambiguous. Verify actual types. Use `also` for additional scoped Python files as described in the [repair guide](REPAIR_MEASUREMENT.md).

- **Conversions.** Python's [JSON decoder](https://docs.python.org/3/library/json.html#json.JSONDecoder) ordinarily produces dictionaries for JSON objects. For `AttributeError`, inspect the receiver before changing access syntax. Test both conversion directions with nested records, empty collections, missing keys, explicit nulls and duplicate values. Mutate the input after decoding and an exported list after encoding to detect unintended sharing. Check [dataclass conversion behavior](https://docs.python.org/3/library/dataclasses.html#dataclasses.asdict) against the wire schema.
- **Completion.** Separate ready, full and finalized states. Test early completion, the last legal input, extra input, repeated completion and later reads and writes. Determine error priority from the API. For example, [Python stream close](https://docs.python.org/3/library/io.html#io.IOBase.close) permits repeated close calls. Other APIs may require an error.
- **Coordinated changes.** Trace producer → adapter → consumer. Compare signatures, object identity, result shape and fields. Verify each class directly and the end-to-end path. Check that a failed transfer preserves both sides when required. Submit changed definitions together with their expected hashes using `patch_exact` and evaluate against public tests. Probe results are diagnostic.

## Repeat the experiments

Run these commands from the repository root with the local WASI dependencies installed. The first three need no model. The live commands require the local model and llama-server.

```text
python tests/test_api_research.py
python tests/live/paired/unfamiliar.py target/api-controls
python tests/live/paired/composed_api.py target/combined-controls
python tests/live/paired/unfamiliar.py target/api-run --live --previous PREVIOUS_EXE --binary UPDATED_EXE
python tests/live/paired/composed_api.py target/combined-run --live --settings target/api-run/manifest.json --previous PREVIOUS_EXE --binary UPDATED_EXE
```

Use fresh output folders. The first paired runner supports `--resume` with the original flags and `--grade-only` on a frozen run. A complete specification goes to both arms. Document retrieval is measured separately. Each run saves prompts, replies, probe data, acceptance decisions and grading seeds. The test families are known to the developer. Private input values are generated after both arms are frozen. Keep the resulting records private.
