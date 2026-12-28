"""Optional pinned JVM workers. Run this module to download to target only."""

import hashlib
import json
import os
from pathlib import Path
from core import ROOT

BASE = ROOT / "target/matrix-env/jvm"
LOCK = json.loads(Path(__file__).with_name("jvm.lock.json").read_text())


def files(fetch=False):
    for key, sha in LOCK.items():
        package, name, version = key.split(":")
        filename = f"{name}-{version}.jar"
        dest = BASE / filename
        if fetch and not dest.exists():
            import urllib.request

            url = f"https://repo.maven.apache.org/maven2/{package.replace('.', '/')}/{name}/{version}/{filename}"
            with urllib.request.urlopen(url, timeout=60) as response:
                data = response.read(100_000_000)
            if hashlib.sha256(data).hexdigest() != sha:
                raise ValueError("unexpected jar digest")
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_bytes(data)
        if dest.is_file():
            if hashlib.sha256(dest.read_bytes()).hexdigest() != sha:
                raise ValueError("unexpected jar digest")
            yield name, dest


def worker(language, source):
    jars = dict(files())
    if not jars:
        raise FileNotFoundError(language)
    cp = os.pathsep.join(map(str, jars.values()))
    if language == "groovy":
        return [], ["java", "-cp", str(jars["groovy"]), "groovy.ui.GroovyMain", source]
    if language == "kotlin":
        lib = str(jars["kotlin-stdlib"])
        return (
            [
                "java",
                "-cp",
                cp,
                "org.jetbrains.kotlin.cli.jvm.K2JVMCompiler",
                "-no-stdlib",
                "-no-reflect",
                "-classpath",
                lib,
                source,
            ],
            ["java", "-cp", "." + os.pathsep + lib, "PriceKt"],
        )
    if language == "scala":
        lib = str(jars["scala-library"])
        return (
            ["java", "-cp", cp, "scala.tools.nsc.Main", "-classpath", lib, source],
            ["java", "-cp", "." + os.pathsep + lib, "Price"],
        )
    raise ValueError(language)


if __name__ == "__main__":
    print(len(dict(files(True))), "verified jars")
