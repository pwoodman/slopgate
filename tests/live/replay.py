"""Regrade reviewed local synthetic OpenCode diffs. This executes their Python tests."""

import argparse
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import bench
import hashlib
from bench import CASES, TEST, prepare, fingerprint, assess


def replay(row, strict=False):
    case = CASES[row["case"]]
    patch = row["diff"]
    paths = {case.module + ".py", TEST}
    if len(patch) > 250000 or "\0" in patch:
        raise ValueError("unexpected patch length or encoding")
    for line in patch.splitlines():
        if line.startswith(
            (
                "diff --git",
                "rename ",
                "copy ",
                "new file ",
                "old mode ",
                "new mode ",
                "deleted file ",
            )
        ):
            raise ValueError("expected a two-file text diff")
        if line.startswith(("--- ", "+++ ")) and line[4:] not in {
            prefix + name for prefix in ("a/", "b/") for name in paths
        }:
            raise ValueError("unexpected patch target")
    with tempfile.TemporaryDirectory(prefix="sg-replay-") as directory:
        root = Path(directory)
        prepare(root, case)
        before = fingerprint(root)
        if strict:
            bench.call(
                root,
                "begin_task",
                title="replay",
                requirements=[case.ticket],
                acceptance=["tests pass"],
                scope=sorted(paths),
                required_suites=[bench.COMMAND.split()],
                strict_repair=True,
            )
        subprocess.run(
            ["git", "apply", "--whitespace=nowarn", "-"],
            cwd=root,
            input=patch.encode(),
            check=True,
            timeout=15,
        )
        after = fingerprint(root)
        if set(before) != set(after) or any(
            after[n] != before[n] for n in before if n not in paths
        ):
            raise ValueError("unexpected file changes")
        outcome = assess(root, case, before)
        # A two-file diff alone cannot reconstruct edits made outside those files.
        compare = [k for k in outcome if k not in ("scope_pass", "quality_pass")]
        if row.get("scope_pass"):
            compare.extend(("scope_pass", "quality_pass"))
        changes = {k: v for k, v in outcome.items() if k in compare and row.get(k) != v}
        if strict:
            result = bench.call(
                root, "run_smart", argv=bench.COMMAND.split(), verify=True
            )
            finished = (
                result["status"] == "PASS"
                and bench.call(root, "finish_task")["status"] == "PASS"
            )
            return dict(
                differences=changes,
                accepted=finished,
                strict_status=result["status"],
                reproductions=result.get("reproductions"),
                independently_valid=outcome["quality_pass"],
                checks=outcome.get("checks", {}),
                mutations=outcome.get("mutations"),
            )
        return changes


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("reports", nargs="+", type=Path)
    p.add_argument("--trusted-synthetic", action="store_true", required=True)
    p.add_argument("--strict-binary", type=Path)
    p.add_argument("--out", type=Path)
    options = p.parse_args()
    if (
        bool(options.out) != bool(options.strict_binary)
        or options.out
        and options.out.exists()
    ):
        p.error("specify both --strict-binary and a fresh --out for strict evaluation")
    if options.strict_binary:
        bench.BINARY = options.strict_binary.resolve(strict=True)
    results = []
    passed = failed = unverified = 0
    for report in options.reports:
        for row in json.loads(report.read_text(encoding="utf8"))["results"]:
            if not row.get("diff") or row["status"] == "UNVERIFIED":
                unverified += 1
                continue
            try:
                differences = replay(row, bool(options.strict_binary))
            except (ValueError, RuntimeError, OSError, subprocess.SubprocessError) as e:
                unverified += 1
                print(row["case"], row["arm"], "UNVERIFIED", str(e)[:130])
                continue
            if options.strict_binary:
                results.append(
                    dict(
                        report_sha256=hashlib.sha256(report.read_bytes()).hexdigest(),
                        case=row["case"],
                        arm=row["arm"],
                        trial=row["trial"],
                        original_status=row["status"],
                        **differences,
                    )
                )
                differences = differences["differences"]
            if differences:
                failed += 1
                print(row["case"], row["arm"], row["trial"], differences)
            else:
                passed += 1
    if options.strict_binary:
        options.out.write_text(
            json.dumps(
                dict(
                    binary_sha256=hashlib.sha256(bench.BINARY.read_bytes()).hexdigest(),
                    matched=passed,
                    unreplayable=unverified,
                    mismatched=failed,
                    results=results,
                ),
                indent=2,
            )
            + "\n"
        )
    print(f"Matched {passed}, mismatches {failed}, unreplayable {unverified}")
    return 1 if failed else 2 if unverified or not passed else 0


if __name__ == "__main__":
    sys.exit(main())
