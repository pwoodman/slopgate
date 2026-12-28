"""Summarize opt-in SlopGate session counters locally. No model or network access."""
import argparse
import json
from collections import Counter, defaultdict
from pathlib import Path


def report(root):
    groups = defaultdict(Counter)
    problems = Counter()
    later_pass = Counter()
    malformed = 0
    for path in sorted((root / ".slopgate").glob("metrics-*.jsonl")):
        if path.is_symlink() or not path.is_file():
            continue
        pending = defaultdict(set)
        with path.open("rb") as stream:
            for line in stream:
                try:
                    row = json.loads(line)
                    key = (row["version"], row["client"], row.get("model_hash", "unknown"),
                           row["tool"], row.get("detail", ""))
                    status = row["status"]
                    problem = row.get("error_code") or row.get("reason") or status
                    task = row["task"]
                    if (not all(isinstance(v, str) for v in (*key, status, problem))
                            or type(task) is not int):
                        raise ValueError()
                    counts = {k: row.get(k, 0) for k in ("duration_ms", "request_bytes", "response_bytes",
                              "checks", "survived", "inconclusive", "repeat")}
                    if any(type(n) is not int or n < 0 for n in counts.values()):
                        raise ValueError()
                except (KeyError, TypeError, ValueError):
                    malformed += 1
                    continue
                group = groups[key]
                group["calls"] += 1
                group["status_" + status] += 1
                group["repeats"] += counts.pop("repeat") > 1
                group.update(counts)
                if row.get("outcome") == "tests_passed":
                    # Test execution and gate acceptance are independent outcomes.
                    group["passing_test_runs"] += 1
                    if task:
                        later_pass.update(pending.pop(task, set()))
                    if status in {"FAIL", "UNVERIFIED"}:
                        problem = "gate_" + status.lower()
                if status in {"tool_error", "REJECTED", "FAIL", "UNVERIFIED", "INTERNAL"}:
                    problems[problem] += 1
                    if task:
                        pending[task].add(problem)
    rows = []
    for (version, client, model, tool, detail), values in sorted(groups.items()):
        rows.append(dict(version=version, client=client, model_hash=model, tool=tool, detail=detail,
                         mean_response_bytes=round(values["response_bytes"] / values["calls"]),
                         mean_duration_ms=round(values["duration_ms"] / values["calls"]), **values))
    return dict(groups=rows, malformed_rows=malformed,
                recurring_problems=[dict(reason=k, events=n, later_test_passes_in_task=later_pass[k])
                                    for k, n in problems.most_common()])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path, nargs="?", default=Path.cwd())
    print(json.dumps(report(parser.parse_args().root), indent=2))
