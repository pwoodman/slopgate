# Multilingual task expansion and scoped-feedback retest

24 December 2026. This is partial coverage of the requested large multilingual model study. The work uses the RC2 Windows executable, SHA-256 `44edb0c3486e147c6d84e03bf90b68ed860de0e42769365c9e910470bb5b8952`, and the modified `install/opencode-v2/scoped.js`.

## What changed

When concurrent scoped edit requests conflict, only the first request is executed. The rejected request now receives a bounded copy of the first result and is instructed to inspect the current version. Stale edits are still never applied. The scoped plugin's 72-test suite passes, including a new conflict regression. The previous five-task Solar retest contains two observed conflicting requests with the new feedback; its independent score was unchanged: 2/5 correct, with three unchanged files. See `target/repair-20261223-2344/expanded-v2-solar/grades.json`. These five familiar cases do not prove a quality improvement.

The matrix's shell test had assumed concurrent JSON-RPC replies were ordered. It now matches and validates IDs. On retest, 13 terminal and argument checks passed and four were unverified because zsh and fish were unavailable; none failed. This corrects the harness, not the MCP executable. See `target/multilingual-v2/terminals-after.json`.

## New task catalog

`tests/live/multilingual_catalog.py` prepares ten common HumanEval tasks per language, with source prompts and independent unit tests: 24 translations from [MultiPL-E](https://huggingface.co/datasets/nuprl/MultiPL-E) and the original Python from [HumanEval](https://github.com/openai/human-eval). The upstream revisions, fixed selection procedure and per-file hashes are recorded in the generated catalog; `tests/live/multilingual_hashes.json` pins the downloaded bytes. No canonical Python solutions are included in the agent-visible catalog. The local catalog is `target/multilingual-v2/catalog-verified.json`. MultiPL-E's repository license includes a restriction against use of its contents as model training data; retain upstream notices and terms when redistributing.

The resulting 250 tasks cover Ada, Clojure, C++, C#, D, Dart, Elixir, Go, Haskell, Java, Julia, JavaScript, Lua, OCaml, PHP, Perl, R, Ruby, Racket, Rust, Scala, shell, Swift, TypeScript and Python. They are function-level problems; they are not an independently rated easy-to-near-impossible set. The 30-language conformance matrix also contains languages not represented by this catalog, so it does not provide ten coding tasks for every language in that matrix. No model-grade results exist for the 24 non-Python languages.

`tests/live/multilingual_edit_controls.py` applies a known whitespace edit and checks stale-hash rejection to the 250 prompts using language-appropriate file extensions. All 250 passed. These are deterministic transport and integrity checks; they do not solve or execute the tasks, establish parser correctness or measure an LLM. The results are `target/multilingual-v2/edit-language-controls.json`.

## Hosted Python pilot

`tests/live/paired/catalog_python.py` offers native file tools to both arms and the current MCP to one arm, with identical prompts. A guard plugin permits only source-file operations; it disables shell and test access. The independent held-out Python tests run in a fuel- and memory-limited WASI guest. All ten upstream reference solutions passed and all ten incomplete starters failed preflight. Those controls are `target/multilingual-v2/python-hosted/controls.json`.

Solar Mini Free, hosted by Kilo, completed three pairs before returning `provider.rate-limit` in the MCP arm of the fourth task. The three completed pairs each passed in both arms; the fourth attempt is incomplete and the remaining tasks were not attempted. The model used native read/edit/write tools in all completed attempts, even with MCP connected. The run therefore does not measure MCP tool effectiveness, establish a speedup or support a general quality claim. Each recorded attempt had zero reported cost. Raw attempts and grades: `target/multilingual-v2/python-hosted/results.json`. No local model or GPU was used.

To complete the requested study, add independently testable tasks for the matrix languages absent from the catalog and meaningful harder repository-level tasks, then run the full paired set with a free hosted provider and isolated execution environments for each language. Keep rate limits, missing environments and unattempted tasks as incomplete rather than counting them as failures or successes. The current WASI worker supports Python only; the other generated programs must not be executed on the host under this pilot's assumptions.
