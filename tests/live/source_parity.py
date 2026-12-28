"""Compare guarded MCP edits to Git on cached development files. No project execution."""

import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path, PurePosixPath
import re
import shutil
import subprocess as sp
import tempfile

import bench
import corpus


def require(ok, reason):
    if not ok:
        raise RuntimeError(reason)


def parse_file(row, path):
    # Only allow validated text hunks. Never pass original filenames or metadata to Git.
    parts = re.split(r"(?m)^diff --git ", row["patch"])[1:]
    marker = "--- a/" + path + "\n+++ b/" + path + "\n"
    changes = [part.split(marker, 1)[1] for part in parts if marker in part]
    if len(changes) != 1:
        raise ValueError("file selection")
    chunks = []
    output = ["--- a/source\n+++ b/source\n"]
    for line in changes[0].splitlines(keepends=True):
        m = re.fullmatch(r"@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@.*\n", line)
        if m:
            chunks.append((int(m[1]), int(m[2] or 1), int(m[4] or 1), []))
            output.append(line.split(" @@")[0] + " @@\n")
        elif chunks and line[0] in " +-" and not line.startswith(("--- ", "+++ ")):
            chunks[-1][-1].append(line)
            output.append(line)
        elif chunks and line.rstrip("\n") == r"\ No newline at end of file":
            lines = chunks[-1][-1]
            if not lines:
                raise ValueError("missing line")
            lines[-1] = lines[-1].removesuffix("\n")
            output.append(line)
        else:
            raise ValueError("unsupported diff")
    hunks = []
    for line, count, added, lines in chunks:
        old = [s[1:] for s in lines if s[0] in " -"]
        new = [s[1:] for s in lines if s[0] in " +"]
        if len(old) != count or len(new) != added or not count or not line:
            raise ValueError("hunk counts")
        hunks.append((line - 1, "".join(old), "".join(new)))
    if not hunks:
        raise ValueError("no hunks")
    return hunks, "".join(output).encode()


def git_apply(folder, data, patch, git):
    target = folder / "source"
    target.write_bytes(data)
    env = {k: v for k, v in os.environ.items() if not k.upper().startswith("GIT_")}
    env.update(
        GIT_CEILING_DIRECTORIES=str(folder.parent),
        GIT_CONFIG_NOSYSTEM="1",
        GIT_CONFIG_GLOBAL=os.devnull,
    )
    proc = sp.run(
        [git, "-c", "core.autocrlf=false", "apply", "--whitespace=nowarn", "-"],
        cwd=folder,
        env=env,
        input=patch,
        capture_output=True,
        timeout=15,
    )
    if proc.returncode:
        raise ValueError("git could not apply file")
    require(target.is_file() and target.read_bytes() != data, "empty reference")
    return target.read_bytes()


def edit_all(root, file, data, hunks):
    text = data.decode("utf8")
    for line, old, new in reversed(hunks):
        start = sum(map(len, text.splitlines(keepends=True)[:line]))
        if text[start : start + len(old)] != old:
            if text.count(old) != 1:
                raise ValueError("ambiguous context")
            start = text.index(old)
        end = start + len(old)
        for span in (0, 160, 1024, 4096):
            a, b = max(0, start - span), end + span
            search = text[a:b]
            if text.count(search) == 1:
                break
        else:
            raise ValueError("repeated context")
        digest = corpus.sha(text.encode())
        result = bench.call(
            root,
            "patch_exact",
            path=file.name,
            search=search,
            replace=text[a:start] + new + text[end:b],
            expected_hash=digest,
        )
        text = text[:start] + new + text[end:]
        require(
            result["after_hash"] == corpus.sha(text.encode())
            and file.read_bytes() == text.encode(),
            "edit mismatch",
        )


def inspect(root, file, data):
    file.write_bytes(data)
    r = bench.call(root, "probe", kind="syntax", target=file.name)
    require(
        r["native_status"] == "UNVERIFIED"
        and r["expected_hash"] == corpus.sha(data)
        and r["engine"] == "tree-sitter",
        "parser metadata",
    )
    require(
        r["status"] in ("PASS", "FAIL", "UNVERIFIED")
        and (r["status"] != "PASS" or r["issue_count"] == 0),
        "inconsistent parser status",
    )
    return dict(
        status=r["status"],
        grammar=r["grammar"],
        issues=r["issue_count"],
        first_line=next((i["line"] for i in r["issues"]), None),
    )


def check(row, proof, git):
    item = dict(id=row["instance_id"], status="UNVERIFIED")
    change = corpus.first_change(row)
    if not change:
        return dict(item, reason="no eligible code hunk")
    path = change[0]
    ext = PurePosixPath(path).suffix
    try:
        data = corpus.source_file(row, path, corpus.ROOT / "target/corpus-files", False)
        item.update(source_sha256=corpus.sha(data), extension=ext)
        require(proof["source_sha256"] == item["source_sha256"], "cache mismatch")
        hunks, patch = parse_file(row, path)
        item["hunks"] = len(hunks)
        with tempfile.TemporaryDirectory(prefix="sg-parity-") as tmp:
            base = Path(tmp)
            ref = base / "reference"
            ref.mkdir()
            root = base / "mcp"
            root.mkdir()
            file = root / ("source" + ext)
            expected = git_apply(ref, data, patch, git)
            item["original"] = inspect(root, file, data)
            edit_all(root, file, data, hunks)
            require(file.read_bytes() == expected, "git parity mismatch")
            item.update(git_parity=True, after_sha256=corpus.sha(expected))
            item["edited"] = inspect(root, file, expected)
            prefix = b"<?php ) ] } ?>\n" if ext == ".php" else b") ] }\n"
            item["malformed"] = inspect(root, file, prefix + expected)
            require(
                len({item[n]["grammar"] for n in ("original", "edited", "malformed")})
                == 1,
                "unstable grammar",
            )
            if item["edited"]["status"] == "PASS":
                require(item["malformed"]["status"] != "PASS", "accepted broken syntax")
                if (
                    item["malformed"]["status"] == "FAIL"
                    and item["malformed"]["first_line"] == 1
                    and item["original"]["status"] == "PASS"
                ):
                    return dict(item, status="PASS")
            return dict(item, reason="syntax needs review")
    except ValueError as e:
        return dict(
            item, reason=str(e)[:70] if type(e) is ValueError else type(e).__name__
        )
    except (RuntimeError, KeyError, sp.SubprocessError, OSError) as e:
        return dict(
            item,
            status="FAIL",
            reason=type(e).__name__
            if not isinstance(e, RuntimeError)
            else str(e).split("{")[0][:70],
        )


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--out", required=True, type=Path)
    p.add_argument("--corpus", required=True, type=Path)
    p.add_argument("--binary", type=Path, default=bench.BINARY)
    args = p.parse_args()
    if args.out.exists():
        p.error("use fresh output")
    bench.BINARY = args.binary.resolve(strict=True)
    digest = corpus.sha(bench.BINARY.read_bytes())
    git = shutil.which("git")
    if not git or not corpus.DATA.is_file():
        p.error("Git and cached source data required")
    prior = json.loads(args.corpus.read_bytes())
    require(
        prior["binary_sha256"] == digest and prior["sha256"] == corpus.DIGEST,
        "wrong corpus",
    )
    proofs = {r["id"]: r for r in prior["reference_edit_controls"]}
    rows = corpus.load()
    splits = corpus.split(rows)
    dev = [r for r in rows if splits[r["instance_id"]] == "development"]
    require(set(proofs) == {r["instance_id"] for r in dev}, "incomplete controls")
    report = dict(
        binary_sha256=digest,
        fixture_sha256=corpus.sha(Path(__file__).read_bytes()),
        corpus_sha256=corpus.DIGEST,
        git=sp.check_output([git, "--version"], text=True).strip(),
        planned=len(dev),
        complete=False,
        results=[],
    )
    args.out.parent.mkdir(exist_ok=True, parents=True)
    with ThreadPoolExecutor(max_workers=3) as pool:
        for item in pool.map(lambda r: check(r, proofs[r["instance_id"]], git), dev):
            report["results"].append(item)
            report["complete"] = len(report["results"]) == len(dev)
            temp = args.out.with_suffix(".json.tmp")
            temp.write_text(json.dumps(report, indent=2) + "\n", encoding="utf8")
            temp.replace(args.out)
    counts = Counter(r["status"] for r in report["results"])
    print(counts, Counter(r.get("reason") for r in report["results"]))
    return 1 if counts["FAIL"] else 2 if counts["UNVERIFIED"] else 0


if __name__ == "__main__":
    raise SystemExit(main())
