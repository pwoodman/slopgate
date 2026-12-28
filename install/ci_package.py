"""Package CI's tested executable for private review. Preserve historical RC ledgers."""
import os
from pathlib import Path
import subprocess
import tomllib
import zipfile


def main():
    root = Path(__file__).resolve().parents[1]
    version = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]
    if os.environ["GITHUB_REF_NAME"] != "v" + version:
        raise SystemExit("The release tag must match v<version> in Cargo.toml")
    binary = root / "target/release" / ("slopgate.exe" if os.name == "nt" else "slopgate")
    subprocess.run([binary, "--json", "self-test"], check=True)
    target = next(line.split(": ", 1)[1] for line in
                  subprocess.check_output(["rustc", "-vV"], text=True).splitlines()
                  if line.startswith("host: "))
    output = root / "dist" / f"slopgate-{version}-{target}.zip"
    output.parent.mkdir(exist_ok=True)
    with zipfile.ZipFile(output, "x", compression=zipfile.ZIP_DEFLATED) as archive:
        archive.write(binary, binary.name)
        for name in ["README.md", "docs/SCOPED_REPAIR.md", "docs/THREAT_MODEL.md"]:
            archive.write(root / name, name)
        install = root / "install"
        for pattern in ["opencode-v2/*.js", "*.mjs", "scoped_run.py", "opencode.py", "behavior_cases.py", "slopgate_*.py"]:
            for path in sorted(install.glob(pattern)):
                archive.write(path, path.relative_to(install))
        archive.writestr("COMMIT", os.environ["GITHUB_SHA"] + "\n")
    with zipfile.ZipFile(output) as archive:
        if archive.testzip() or not {binary.name, "opencode-v2/index.js", "scoped_run.py", "opencode.py"} <= set(archive.namelist()):
            raise SystemExit("Incomplete or corrupt release archive")
    print(output)


if __name__ == "__main__":
    main()
