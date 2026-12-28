# Policy

The policy file is `.slopgate/policy.json` or the file named by `SLOPGATE_POLICY`. An environment path outside the workspace is a trusted location. The external file takes precedence. A local file can narrow the default permissions. It cannot grant shell, network or arbitrary executable access. Use `slopgate init` before modifying individual fields and reopen the server after changes.

| Field | Default | Meaning |
| --- | --- | --- |
| schema | 1 | Document version. |
| fail_closed_unverified | true | A required check that cannot be run does not pass. |
| allow_zero_tests | false | A required test run that discovered nothing stays unverified. |
| capabilities | [] | External policy only. Pin private verifier files and require a frozen contract, repeated controls and full knockout verification. See [behavior setup](benchmarks/behavior/README.md). |
| acceptance_tests | [] | External policy only. Pin reviewed tests by SHA-256 and require named cases for the original requirement labels. See the [setup guide](benchmarks/specialists/README.md). |
| required_suites | [] | Exact test argv arrays required for every task. |
| component_suites | {} | Relative filenames or directory prefixes mapped to exact test argv arrays. A change or deletion activates that component and known transitive importers using original and current dependency graphs. |
| allowed_commands | absent | Optional list of permitted argv arrays. An empty list denies execution. The executable checks still apply. |
| shell_approved | false | Structured argv is the only command form. |
| shell_script_sha256 | none | The only script hash allowed when shell mode is on. |
| adversarial | false | Refuses local execution because a trusted external sandbox is required. |
| max_file_bytes | 1000000 | Index skip limit. |
| max_log_bytes | 8388608 | Captured output quota. Excess is UNVERIFIED. |
| command_timeout_ms | 120000 | Wall clock limit for one command. |
| max_parallel | 4 | Reserved cap, 1 through 32. |
| http_allow | empty | Hosts a probe may call. |
| allow_loopback_http | false | Permits HTTP to 127.0.0.1 for a local fixture. |
| doc_network | false | Remote documentation fetches stay off until set. |
| binaries | built-in list | Program names `run_smart` may execute. |
| extra_binary_paths | empty | Absolute paths accepted in addition to PATH. |
| regen_commands | empty | Argv used by `regenerate_artifacts`. Empty is UNVERIFIED. |
| layer_rules | domain forbids http, cli, mcp | Dependency direction checks. |
| require_acceptance_evidence | true | `finish_task` requires acceptance criteria. |
| cache_hermetic_only | true | External or networked results are not reused. |

## Mixed projects

Merge the relevant fields into a complete generated policy. The file and directory names use forward slashes. Use a dot to match the entire project. Globs are unsupported. No suite runs merely because it was declared. Request each command explicitly. A narrow passing rerun cannot clear a different failing selection.

```json
{
  "required_suites": [["python", "-m", "unittest", "tests.test_contract"]],
  "component_suites": {
    "web": [["node", "--test", "--test-reporter=tap"]],
    "billing": [["python", "-m", "pytest", "-q", "tests/billing"]],
    "shared/schema.proto": [["go", "test", "-json", "-count=1", "./..."], ["cargo", "test", "--locked"]]
  }
}
```

At most 32 suite entries may be specified in policy. The dedicated Python repair profile requires compatible Python regression suites. Use the general profile when a task also requires unrelated toolchains. See [capabilities](CAPABILITIES.md) for distinctions between runner discovery and acceptance.
