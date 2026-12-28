"""Package a reviewed local source snapshot and verified reports without build state."""

import hashlib
import json
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
FILES = [
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    "Dockerfile",
    ".dockerignore",
    ".slopgateignore",
    ".gitignore",
    "README.md",
    "BUILD_STATE.md",
    "BUILD_HISTORY.md",
    "DECISIONS.md",
    ".github/workflows/ci.yml",
]
SUFFIXES = {
    "src": {".rs", ".py", ".go", ".java", ".cs", ".js", ".rb", ".php"},
    "install": {".py", ".sh", ".ps1", ".cmd", ".mjs", ".js"},
    "tests": {".py", ".rs", ".json", ".md", ".cjs", ".txt", ".mjs", ".ps1"},
    "fixtures": {".json", ".py", ".cs", ".go", ".java", ".js", ".sql", ".txt"},
    "examples": {".rs"},
    "docs": {".md", ".json"},
}


def sha(data):
    return hashlib.sha256(data).hexdigest()


def inputs():
    paths = [ROOT / p for p in FILES]
    for folder, exts in SUFFIXES.items():
        for parent, dirs, names in (ROOT / folder).walk():
            dirs[:] = [
                n
                for n in dirs
                if n
                not in {
                    "node_modules",
                    "__pycache__",
                    ".slopgate",
                    ".git",
                    "target",
                    ".venv",
                }
                and not (parent / n).is_symlink()
                and not (parent / n).is_junction()
            ]
            paths.extend(parent / name for name in names if Path(name).suffix in exts)
    files = {}
    for path in sorted(paths):
        if path.is_symlink() or path.resolve(strict=True) != path:
            raise ValueError("indirect input")
        raw = path.read_bytes()
        if b"\0" in raw or len(raw) > 2000000:
            raise ValueError("review input " + path.name)
        files[path.relative_to(ROOT).as_posix()] = raw
    for folder in (
        "docs/benchmarks/implementation/",
        "docs/benchmarks/pilot/retest/",
        "docs/benchmarks/pilot/compact/",
        "docs/benchmarks/repairs/",
        "docs/benchmarks/routing/",
        "docs/benchmarks/quality/",
        "docs/benchmarks/assistance/",
        "docs/benchmarks/compatibility/",
        "docs/benchmarks/project/",
        "docs/benchmarks/specialists/",
        "docs/benchmarks/review/",
        "docs/benchmarks/behavior/",
        "docs/benchmarks/rc2/",
    ):
        ledger = json.loads(files[folder + "ledger.json"])
        for name, digest in ledger["artifacts"].items():
            if sha(files[folder + name]) != digest:
                raise ValueError("changed report " + name)
    current = json.loads(files["docs/benchmarks/rc2/ledger.json"])
    pinned = {**current["source_sha256"],
              **{"install/" + key: value for key, value in current["launcher_sha256"].items()}}
    for name, digest in pinned.items():
        if name not in files or sha(files[name]) != digest:
            raise ValueError("missing or changed source input " + name)
    return files


def main():
    files = inputs()
    sums = "".join(
        f"{sha(data)}  {name}\n" for name, data in sorted(files.items())
    ).encode()
    files["SOURCE-SHA256SUMS"] = sums
    out = ROOT / "dist" / ("slopgate-source-" + sha(sums)[:12] + ".zip")
    out.parent.mkdir(exist_ok=True)
    with zipfile.ZipFile(out, "x") as z:
        for name, raw in sorted(files.items()):
            item = zipfile.ZipInfo(name, (2026, 12, 18, 0, 0, 0))
            item.create_system = 3
            item.external_attr = (0o100755 if name.endswith(".sh") else 0o100644) << 16
            item.compress_type = zipfile.ZIP_DEFLATED
            z.writestr(item, raw)
    with zipfile.ZipFile(out) as z:
        if sorted(z.namelist()) != sorted(files) or any(
            z.read(name) != raw for name, raw in files.items()
        ):
            raise ValueError("source archive mismatch")
    digest = sha(out.read_bytes())
    out.with_suffix(".zip.sha256").write_text(
        f"{digest}  {out.name}\n", encoding="utf8"
    )
    print(out.name, len(files), "files", digest)


if __name__ == "__main__":
    main()
