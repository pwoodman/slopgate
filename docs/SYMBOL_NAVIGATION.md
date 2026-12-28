# Find a declaration and check its callers

Use the general SlopGate MCP profile for this workflow. The [project skill](../.agents/skills/slopgate-repair/SKILL.md) includes a repair and verification sequence. The examples assume a project with `src/api.py` and `tests/test_api.py`.

## Search before reading source

Send the following arguments to `repo_map`.

```json
{"query":"total","subdir":"src","max_lines":10}
```

The server searches the names in the existing declaration index, including names absent from the ordinary six-name preview. Exact spelling ranks first, followed by ASCII case-insensitive equality, prefixes and substrings. Within a group results follow the index's file and declaration order. Use a short name such as `total` for methods. The index can store unqualified names. Query text is literal and limited to 128 characters.

Each result in `lines` contains a path, language, symbol, kind, confidence and one-based inclusive `start` and `end`. Names in the response are limited to 128 bytes. Read the returned range with `inspect` for exact source and the current edit hash. For example, if the selected row points to lines 10 and 11, use the following arguments.

```json
{"path":"src/api.py","start":10,"end":11}
```

Search pages report `total_matches`, `remaining_matches`, index omissions and `next_cursor`. Supply a returned cursor as `cursor` with the same query and directory. A page stops at the row limit or about 3,800 bytes of rows, always allowing one row. Restart after a tree or selection change. Search uses directory boundaries, so `src` excludes `src2`. Omit `query` for the original file map.

## Inspect nearby behavior

For functions supported by the [symbol probe](API_SYMBOL_HEALTH.md), send the following arguments to `probe`.

```json
{"kind":"symbol","target":"src/api.py","symbol":"total","discover":true}
```

Use the indexed spelling of the target path. The server checks direct incoming import edges and likely tests in the existing dependency graph. Explicit `also` files have priority. It fills the remaining slots up to three related files in total, preferring higher-confidence imports, then lower-confidence imports, then test filenames. Tests come first within each group. Explicit files retain normal error handling. Omit `discover` to scan only the paths you name.

- `discovery.files` explains why each extra file was selected. `scanned` inside `discovery` counts successful automatic reads.
- `discovery.skipped` counts failed automatic reads, including redacted or malformed input. `discovery.omitted` counts additional candidates beyond the budget. Either makes `truncated` true. The usual caps on outgoing calls and caller examples also apply.
- Check `possible_callers` against actual source. For more context use `impact` with `{"paths":["src/api.py"],"direction":"reverse","depth":1}`, then inspect individual files. Explicit related reads can help with aliases.

These are static hints. Extraction varies by language. Shadowing, aliases, re-exports, reflection, generated code, skipped files and same-named methods can hide callers or introduce false matches. No result proves a symbol is unused. Neither lookup grants edit permission or supplies test evidence.

## What informed the design

| Evidence | Decision |
| --- | --- |
| [Serena v2.1.0 symbol tools](https://github.com/oraios/serena/blob/5e4f5cd173c7ff3eed37ee3f1de6c266b937c5dc/src/serena/tools/symbol_tools.py) expose name matching and optional substring search. [Issue 1181](https://github.com/oraios/serena/issues/1181) concerned many matches. The [response improvements](https://github.com/oraios/serena/pull/1190) landed before v2.1.0. | Return ranked ranges and a count, then let the agent choose which body to read. The issue motivated a test for broad results. |
| [GitNexus v1.6.12](https://github.com/abhigyanpatwari/GitNexus/blob/c4ecf398de637cf779ab2238e69958cfd5d601ce/README.md) describes symbol context, impact analysis and bounded replies. [Issue 802](https://github.com/abhigyanpatwari/GitNexus/issues/802) reports missed generic TypeScript callers. | Reuse SlopGate's graph and parse a limited set of caller files. Include a generic TypeScript call in the tests. The issue is a test idea, with no assumption about current GitNexus behavior. |
| Superpowers v7.1.0 describes [systematic debugging](https://github.com/obra/superpowers/blob/522986dabe61efd8bee711a6ffe30df679cf6195/skills/systematic-debugging/SKILL.md) and [verification before completion](https://github.com/obra/superpowers/blob/522986dabe61efd8bee711a6ffe30df679cf6195/skills/verification-before-completion/SKILL.md). | The skill connects the reproduction, guarded edit, final tests and acceptance receipt. |
| In an [August 2025 Claude Code discussion](https://www.reddit.com/r/ClaudeAI/comments/1mp6di0/mcps_that_are_part_of_my_daytoday_claude_code/), one user valued reference lookup on a legacy project. A reply described missing part of a mixed-language repository. These are anecdotes. | Test mixed-language search and keep an explicit file selection option. |
| [Yang et al., NeurIPS 2024](https://proceedings.neurips.cc/paper_files/paper/2024/hash/5a7c947568c1b1328ccc5230172e1e7c-Abstract-Conference.html) report a [search interface comparison in Table 3](https://arxiv.org/html/2405.15793v2#S5.T3). On 300 SWE-bench Lite tasks, GPT-4 Turbo resolved 18% with summarized search, 12% with iterative search and 15.7% without search. | Prefer a summary with directly usable locations. Those results concern SWE-agent and its benchmark. The [NVIDIA NIM benchmark](benchmarks/nim-navigation-20261227/README.md) measures SlopGate on 12 synthetic Python repairs with known file paths. |

## Reproduce the local checks

On Windows x64, both strategies returned the expected source and current edit hash. The executable SHA-256 was `37bbddc0ff5fccf85850b78bef62edd3e54dea4f07c01bf256185adc1d36cce1`.

| Lookup through exact inspection | MCP calls | Response bytes |
| --- | ---: | ---: |
| File map and batched outlines | 25 | 54,786 |
| Ranked declaration search | 2 | 1,453 |

Run the following commands after building on Windows. On other systems omit the executable suffix.

```sh
python tests/symbol_navigation.py target/release/slopgate.exe
python tests/symbol_navigation_cost.py target/release/slopgate.exe
```

The comparison uses 60 small Python files with the sole target as the eighth declaration in the last file. The baseline pages the file map and requests outlines in batches of three for files with hidden declarations. The alternative searches the same index. Both then read the exact symbol and check its file hash on the same executable. Counts cover MCP calls and response bytes in compact structured mode. This deliberately difficult case for map browsing measures neither elapsed time nor token usage. It makes no comparison to a local text search.
