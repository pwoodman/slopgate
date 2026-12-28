"""Opt-in verified Windows archives. Extract only under target, never install a system service."""

from pathlib import Path
import hashlib
import json
import shutil
import subprocess
import urllib.request
import zipfile
from core import ROOT

BASE = ROOT / "target/matrix-env/archives"


def fetch(row):
    path = BASE / row["name"]
    if not path.exists():
        tmp = path.with_suffix(".part")
        with (
            urllib.request.urlopen(row["url"], timeout=120) as resp,
            tmp.open("wb") as handle,
        ):
            shutil.copyfileobj(resp, handle)
    else:
        tmp = path
    with tmp.open("rb") as data:
        if hashlib.file_digest(data, "sha256").hexdigest() != row["sha256"]:
            raise ValueError("archive mismatch " + row["name"])
    if tmp != path:
        tmp.replace(path)


def extract(*args):
    subprocess.run(
        [str(a) for a in args],
        cwd=BASE,
        check=True,
        stdout=subprocess.DEVNULL,
        timeout=180,
    )


def setup():
    BASE.mkdir(exist_ok=True, parents=True)
    for row in json.loads(Path(__file__).with_name("windows.lock.json").read_text()):
        fetch(row)
    for name in ("lessmsi", "innounp"):
        with zipfile.ZipFile(BASE / (name + ".zip")) as z:
            z.extractall(BASE / name)
    for src, dst in [("7zip", "seven"), ("sbcl", "lisp")]:
        if not (BASE / dst / "SourceDir").exists():
            extract(BASE / "lessmsi/lessmsi.exe", "x", src + ".msi", dst + "\\")
    if not (BASE / "r-runtime/{app}/bin/x64/Rscript.exe").exists():
        extract(BASE / "innounp/innounp.exe", "-x", "-y", "-dr-runtime", "r.exe")
    seven = BASE / "seven/SourceDir/Files/7-Zip/7z.exe"
    for name in (
        "elixir.zip",
        "postgresql.zip",
        "mariadb.zip",
        "mysql.zip",
        "helm.zip",
        "terraform.zip",
        "erlang.exe",
    ):
        extract(seven, "x", "-o" + Path(name).stem, "-aos", "-y", name)
    if not (BASE / "ghc-9.6.7-x86_64-unknown-mingw32/bin/runghc.exe").exists():
        extract("tar", "-xf", "ghc.tar.xz")
    erlang = BASE / "erlang"
    bindir = erlang / "erts-17.1.3/bin"
    release = erlang / "releases/29"
    (erlang / "bin").mkdir(exist_ok=True)
    for src in [*release.glob("*.boot"), *release.glob("*.script")]:
        shutil.copyfile(src, erlang / "bin" / src.name)
    ini = (
        "[erlang]\nBindir="
        + str(bindir)
        + "\nProgname=erl\nRootdir="
        + str(erlang)
        + "\n"
    )
    (bindir / "erl.ini").write_text(ini.replace("\\", "\\\\"), encoding="utf8")


if __name__ == "__main__":
    setup()
