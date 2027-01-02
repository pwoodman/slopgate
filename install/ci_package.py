"""Build and smoke-test a release archive on its native runner."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import tomllib
import zipfile


def dependencies(root, target, archive):
    """Package Cargo notices for the selected platform, including build dependencies."""
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", target],
        cwd=root,
    ))
    lock = tomllib.loads((root / "Cargo.lock").read_text(encoding="utf-8"))
    hashes = {(p["name"], p["version"]): p.get("checksum") for p in lock["package"]}
    supplement = "THIRD_PARTY_NOTICES.txt"
    text = (root / "install" / supplement).read_text(encoding="utf-8")
    covered = {name for line in text.splitlines() if line.startswith("Packages: ")
               for name in line.split()[1:]}
    archive.writestr(supplement, text)
    records = []
    for dep in sorted(metadata["packages"], key=lambda p: p["id"]):
        if dep["id"] == metadata["resolve"]["root"]:
            continue
        name, version = dep["name"], dep["version"]
        key = f"{name}-{version}"
        location = Path(dep["manifest_path"]).parent
        record = {field: dep[field] for field in ("name", "version", "license", "repository")}
        record["crate_sha256"] = hashes[name, version]
        record["source"] = f"https://static.crates.io/crates/{name}/{key}.crate"
        notices = []
        for file in sorted(location.iterdir()):
            if file.is_file() and file.name.lower().startswith(("license", "copying", "notice", "copyright")):
                notices.append(f"notices/{key}/{file.name}")
                archive.write(file, notices[-1])
        if not notices and key in covered:
            notices.append(supplement)
        if not notices or not record["license"] or not record["crate_sha256"]:
            raise ValueError(f"Review missing dependency notices or metadata for {key}")
        record["notices"] = notices
        if "MPL-2.0" in record["license"]:
            # Preserve the exact, unmodified source package from Cargo's registry cache.
            registry = location.parents[2]
            source = registry / "cache" / location.parent.name / f"{key}.crate"
            if hashlib.sha256(source.read_bytes()).hexdigest() != record["crate_sha256"]:
                raise ValueError(f"Source checksum mismatch for {key}")
            record["bundled_source"] = f"sources/{key}.crate"
            archive.write(source, record["bundled_source"])
        records.append(record)
    archive.writestr("dependencies.json", json.dumps(records, indent=2) + "\n")
    print(f"Packaged notices for {len(records)} dependencies on {target}")


def smoke_test(output, binary, version, commit):
    with tempfile.TemporaryDirectory() as work:
        folder = Path(work)
        with zipfile.ZipFile(output) as archive:
            required = {binary.name, "opencode-v2/index.js", "scoped_run.py", "opencode.py",
                        "dependencies.json", "LICENSE-MIT", "LICENSE-APACHE", "COMMIT"}
            names = set(archive.namelist())
            if archive.testzip() or not required <= names or len(names) != len(archive.namelist()):
                raise ValueError("Incomplete, duplicate or corrupt release archive")
            deps = json.loads(archive.read("dependencies.json"))
            if not deps or any(not d["notices"] or not set(d["notices"]) <= names for d in deps):
                raise ValueError("Incomplete dependency notices")
            if archive.read("COMMIT").decode().strip() != commit:
                raise ValueError("Wrong archive revision")
            archive.extractall(folder)
        exe = folder / binary.name
        if exe.read_bytes() != binary.read_bytes():
            raise ValueError("Extracted executable differs from tested build")
        exe.chmod(0o755)
        if subprocess.check_output([exe, "--version"], cwd=folder, text=True).strip() != f"slopgate {version}":
            raise ValueError("Unexpected executable version")
        subprocess.run([exe, "--json", "self-test"], cwd=folder, check=True, timeout=120)
        subprocess.run(["node", "--input-type=module", "-e",
                        "await import('./opencode-v2/index.js')"], cwd=folder, check=True, timeout=30)
        subprocess.run([sys.executable, "-I", "tests/live/test_evolution.py", exe,
                        folder / "tests/live/evolution.py"], check=True, timeout=270)
        print(f"Extracted {len(names)} members and verified {version} at {commit}")


def main():
    root = Path(__file__).resolve().parents[1]
    version = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]
    if os.environ["GITHUB_REF_TYPE"] == "tag" and os.environ["GITHUB_REF_NAME"] != "v" + version:
        raise SystemExit("The release tag must match v<version> in Cargo.toml")
    commit = os.environ["GITHUB_SHA"]
    if subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=root, text=True).strip() != commit:
        raise SystemExit("The checkout must match GITHUB_SHA")
    binary = root / "target/release" / ("slopgate.exe" if os.name == "nt" else "slopgate")
    target = next(line.split(": ", 1)[1] for line in
                  subprocess.check_output(["rustc", "-vV"], text=True).splitlines()
                  if line.startswith("host: "))
    output = root / "dist" / f"slopgate-{version}-{target}.zip"
    output.parent.mkdir(exist_ok=True)
    # Registry tarballs can store the Unix epoch. ZIP dates begin in 1980.
    with zipfile.ZipFile(output, "x", compression=zipfile.ZIP_DEFLATED, strict_timestamps=False) as archive:
        archive.write(binary, binary.name)
        for name in ["README.md", "LICENSE-APACHE", "LICENSE-MIT", "docs/SCOPED_REPAIR.md",
                     "docs/THREAT_MODEL.md", "docs/CHANGE_REVIEW.md", "docs/EVOLUTION_BENCHMARK.md",
                     "tests/live/evolution.py"]:
            archive.write(root / name, name)
        install = root / "install"
        for pattern in ["opencode-v2/*.js", "*.mjs", "scoped_run.py", "opencode.py", "behavior_cases.py", "slopgate_*.py"]:
            for path in sorted(install.glob(pattern)):
                archive.write(path, path.relative_to(install))
        dependencies(root, target, archive)
        archive.writestr("COMMIT", commit + "\n")
    smoke_test(output, binary, version, commit)
    print(f"{hashlib.sha256(output.read_bytes()).hexdigest()}  {output.name}")


if __name__ == "__main__":
    main()
