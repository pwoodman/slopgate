"""Opt-in Windows x64 worker archives for local tests. Installs only under target."""

from concurrent.futures import ThreadPoolExecutor
import hashlib
import shutil
import subprocess
import urllib.request
import zipfile
from core import ROOT

BASE = ROOT / "target/matrix-env"
ARCHIVES = {
    "godot.zip": (
        "https://github.com/godotengine/godot/releases/download/4.5.1-stable/Godot_v4.5.1-stable_win64.exe.zip",
        "defccc78669e644861b4247626b01ae362cd9f23975edf19c8bfd2eb1f6a1783",
    ),
    "dart.zip": (
        "https://storage.googleapis.com/dart-archive/channels/stable/release/3.9.4/sdk/dartsdk-windows-x64-release.zip",
        "d93e23a5ee0d5d4422e38b2eac9078f42ab44ba89ee659bb0a454719b576b284",
    ),
    "ruby.7z": (
        "https://github.com/oneclick/rubyinstaller2/releases/download/RubyInstaller-3.4.8-1/rubyinstaller-3.4.8-1-x64.7z",
        "d1c3ba83ae748c08e35e0b1d9939d45dbca7925e0a8bf84a42860bf19847e0d6",
    ),
}


def fetch(name):
    url, digest = ARCHIVES[name]
    BASE.mkdir(exist_ok=True, parents=True)
    archive = BASE / name
    if not archive.exists():
        temporary = archive.with_suffix(".part")
        with (
            urllib.request.urlopen(url, timeout=90) as response,
            temporary.open("wb") as dest,
        ):
            shutil.copyfileobj(response, dest)
        with temporary.open("rb") as src:
            if hashlib.file_digest(src, "sha256").hexdigest() != digest:
                raise ValueError("archive digest mismatch")
        temporary.replace(archive)
    with archive.open("rb") as data:
        if hashlib.file_digest(data, "sha256").hexdigest() != digest:
            raise ValueError("local archive mismatch")
    if name.endswith(".zip"):
        with zipfile.ZipFile(archive) as z:
            if any(
                not (BASE / p).resolve().is_relative_to(BASE.resolve())
                for p in z.namelist()
            ):
                raise ValueError("archive path outside target")
            z.extractall(BASE)
    elif not (BASE / "rubyinstaller-3.4.8-1-x64/bin/ruby.exe").exists():
        subprocess.run(["tar", "-xf", archive, "-C", BASE], check=True)
    return name


if __name__ == "__main__":
    with ThreadPoolExecutor(max_workers=2) as pool:
        for name in pool.map(fetch, ARCHIVES):
            print("verified", name)
