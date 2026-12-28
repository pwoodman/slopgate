"""Pinned SWE-bench Multilingual inputs and non-executing MCP edit controls.

Keep the Parquet and reference material outside all model roots. Never run eval_script here.
A successful edit control is NOT a ticket resolution or a substitute for upstream grades.
"""

import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
from pathlib import Path, PurePosixPath
import re
import tempfile
import urllib.request
import urllib.parse
import subprocess
import sys

import bench

REV = "846e647b9f33c0b51b739d005d13d85493c9af09"
URL = f"https://huggingface.co/datasets/SWE-bench/SWE-bench_Multilingual/resolve/{REV}/data/test-00000-of-00001.parquet"
DIGEST = "92abca7cb527b41a9f66d03a26ce441ff7319e3a49f985998fd56be4bb9b08b2"
ROOT = bench.ROOT
DATA = ROOT / "target/multilingual.parquet"


def sha(raw):
    return hashlib.sha256(raw).hexdigest()


def load():
    import duckdb

    if not DATA.exists():
        DATA.parent.mkdir(parents=True, exist_ok=True)
        with urllib.request.urlopen(URL, timeout=45) as response:
            data = response.read(4_000_000)
        if sha(data) != DIGEST:
            raise ValueError("unexpected dataset revision")
        DATA.write_bytes(data)
    if sha(DATA.read_bytes()) != DIGEST:
        raise ValueError("local dataset failed content validation")
    table = duckdb.read_parquet(str(DATA))
    rows = sorted(
        (dict(zip(table.columns, row)) for row in table.fetchall()),
        key=lambda r: r["instance_id"],
    )
    if len({r["instance_id"] for r in rows}) != 300:
        raise ValueError("duplicate or missing tickets")
    return rows


def split(rows):
    counts = Counter(r["repo"] for r in rows)
    held = set()
    for repo in sorted(counts, key=lambda s: sha(("sg-v1/" + s).encode())):
        if sum(counts[r] for r in held) >= len(rows) / 4:
            break
        held.add(repo)
    return {
        r["instance_id"]: ("holdout" if r["repo"] in held else "development")
        for r in rows
    }


def public(r, partition):
    if not re.fullmatch(r"[\w.-]+/[\w.-]+", r["repo"]) or not re.fullmatch(
        "[a-f0-9]{40}", r["base_commit"]
    ):
        raise ValueError("invalid repository pin")
    return dict(
        id=r["instance_id"],
        partition=partition,
        repo=r["repo"],
        base_commit=r["base_commit"],
        issue_sha256=sha(r["problem_statement"].encode()),
        regression_ids=len(r["FAIL_TO_PASS"]),
        preservation_ids=len(r["PASS_TO_PASS"]),
        resolution="UNVERIFIED",
    )


def source_file(r, path, cache, fetch):
    # Pinned public source only. Never clone hooks, build projects or run downloaded code.
    url = "https://raw.githubusercontent.com/{}/{}/{}".format(
        r["repo"], r["base_commit"], urllib.parse.quote(path)
    )
    dest = cache / sha(url.encode())
    if dest.is_file():
        return dest.read_bytes()
    if not fetch:
        raise ValueError("snapshot not cached")
    with urllib.request.urlopen(url, timeout=20) as request:
        data = request.read(1_000_001)
    if len(data) > 1_000_000 or b"\x00" in data:
        raise ValueError("source exceeds text limit")
    dest.write_bytes(data)
    return data


def first_change(r):
    paths = []
    for patch in re.split(r"(?m)^diff --git ", r["patch"])[1:]:
        match = re.search(r"(?m)^--- a/([^\n]+)\n\+\+\+ b/([^\n]+)\n", patch)
        if not match or match[1] != match[2]:
            continue
        path = match[1]
        if (
            not re.fullmatch(r"[\w./+@ -]+", path)
            or any(p in ("..", ".git", ".slopgate") for p in PurePosixPath(path).parts)
            or path.startswith("/")
        ):
            continue
        if PurePosixPath(path).suffix.lower() not in {
            ".rs",
            ".cs",
            ".cpp",
            ".c",
            ".cc",
            ".h",
            ".java",
            ".go",
            ".js",
            ".jsx",
            ".ts",
            ".tsx",
            ".php",
            ".rb",
            ".py",
            ".kt",
            ".swift",
        }:
            continue
        for h in re.finditer(
            r"(?ms)^@@ -(\d+)(?:,\d+)? \+\d+(?:,\d+)? @@[^\n]*\n(.*?)(?=^@@ |\Z)", patch
        ):
            lines = h[2].splitlines(keepends=True)
            old = "".join(line[1:] for line in lines if line.startswith((" ", "-")))
            new = "".join(line[1:] for line in lines if line.startswith((" ", "+")))
            if (
                old
                and old != new
                and len(old) + len(new) < 16000
                and not any(line.startswith("\\") for line in lines)
            ):
                paths.append((path, int(h[1]) - 1, old, new))
    return next(iter(paths), None)


def control(row, cache, fetch):
    result = {"id": row["instance_id"], "status": "UNVERIFIED"}
    change = first_change(row)
    if not change:
        return dict(result, reason="no eligible code hunk")
    path, first, old, new = change
    try:
        data = source_file(row, path, cache, fetch)
        result.update(source_sha256=sha(data), extension=PurePosixPath(path).suffix)
        source = data.decode("utf8")
        if "\r\n" in source:
            old, new = old.replace("\n", "\r\n"), new.replace("\n", "\r\n")
        offset = sum(map(len, source.splitlines(keepends=True)[:first]))
        if source[offset : offset + len(old)] != old:
            if source.count(old) != 1:
                return dict(result, reason="source and diff bytes disagree")
            # Git can apply an exact hunk at a shifted line. No fuzzy matching.
            offset = source.index(old)
            result["relocated_exact_hunk"] = True
        reference = (source[:offset] + new + source[offset + len(old) :]).encode()
        # Include extra context if needed to make a hunk unique.
        if source.count(old) != 1:
            start = max(offset - 160, 0)
            end = offset + len(old) + 160
            new = source[start:offset] + new + source[offset + len(old) : end]
            old = source[start:end]
        if source.count(old) != 1:
            return dict(result, reason="nonunique hunk")
        with tempfile.TemporaryDirectory(prefix="sg-corpus-") as tmp:
            root = Path(tmp)
            filename = "source" + PurePosixPath(path).suffix
            target = root / filename
            target.write_bytes(data)
            read = bench.call(root, "inspect", path=filename)
            if read["expected_hash"] != sha(data):
                return dict(result, status="FAIL", reason="source hash")
            edit = bench.call(
                root,
                "patch_exact",
                path=filename,
                expected_hash=read["expected_hash"],
                search=old,
                replace=new,
            )
            if edit["after_hash"] != sha(reference) or target.read_bytes() != reference:
                return dict(result, status="FAIL", reason="unexpected edit")
            try:
                bench.call(
                    root,
                    "patch_exact",
                    path=filename,
                    expected_hash=read["expected_hash"],
                    search=old,
                    replace=new,
                )
            except RuntimeError as error:
                if "hash_conflict" in str(error) and target.read_bytes() == reference:
                    return dict(result, status="PASS")
            return dict(result, status="FAIL", reason="stale edit did not fail safely")
    except (UnicodeError, OSError, ValueError, subprocess.TimeoutExpired) as exc:
        return dict(result, reason=type(exc).__name__)
    except (RuntimeError, KeyError) as exc:
        return dict(result, status="FAIL", reason=type(exc).__name__)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--binary", type=Path, default=bench.BINARY)
    p.add_argument("--fetch-files", action="store_true")
    p.add_argument("--controls", action="store_true")
    args = p.parse_args()
    if args.out.exists():
        p.error("use a new path")
    rows = load()
    splits = split(rows)
    report = {
        "source": URL,
        "sha256": DIGEST,
        "dataset_license": "MIT",
        "repository_licenses": "Upstream repository terms apply to individual snapshots",
        "tickets": [public(r, splits[r["instance_id"]]) for r in rows],
    }
    print(Counter(splits.values()), flush=True)
    if args.controls:
        bench.BINARY = args.binary.resolve(strict=True)
        cache = ROOT / "target/corpus-files"
        cache.mkdir(exist_ok=True)
        report["binary_sha256"] = sha(bench.BINARY.read_bytes())
        with ThreadPoolExecutor(max_workers=3) as pool:
            checks = list(
                pool.map(
                    lambda r: control(r, cache, args.fetch_files),
                    [r for r in rows if splits[r["instance_id"]] == "development"],
                )
            )
        report["reference_edit_controls"] = checks
        print(
            Counter(r["status"] for r in checks),
            Counter(r["reason"] for r in checks if "reason" in r),
        )
    args.out.parent.mkdir(exist_ok=True, parents=True)
    args.out.write_text(json.dumps(report, indent=2) + "\n", encoding="utf8")
    return int(
        any(c["status"] == "FAIL" for c in report.get("reference_edit_controls", []))
    )


if __name__ == "__main__":
    sys.exit(main())
