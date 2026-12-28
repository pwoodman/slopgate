"""Compare bounded syntax context with real C/C++ and TypeScript compiler outcomes."""

import argparse
import hashlib
import json
import shutil
import subprocess
import tempfile
from pathlib import Path

from automation import check, session, write


def compile_case(root, args, expected=None):
    proc = subprocess.run(args, cwd=root, check=False, capture_output=True, timeout=30)
    output = proc.stdout + proc.stderr
    if expected:
        check(proc.returncode != 0 and expected.encode() in output, output[:400])
    else:
        check(proc.returncode == 0, output[:400])
    return proc.returncode


def compare(binary, root):
    compiler = shutil.which("clang++")
    tsc = shutil.which("tsc")
    check(compiler and tsc, "clang++ and tsc are required")
    tsc = Path(tsc)
    script = tsc.parent / "node_modules/typescript/bin/tsc"
    ts = ["node", str(script)] if script.is_file() else [str(tsc)]
    flags = [
        "-x",
        "c++",
        "-std=c++20",
        "-Iinclude",
        "-DVALUE=7",
        "-fsyntax-only",
        "shared.h",
    ]
    row = {"directory": str(root), "file": "shared.h", "arguments": [compiler, *flags]}
    write(
        root,
        {
            "compile_commands.json": json.dumps([row]),
            "shared.h": '#include "constants.h"\nnamespace api { static_assert(VALUE==expected); }\n',
            "include/constants.h": "constexpr int expected=7;\n",
            "ui/item.ts": "let price:number=null;\n",
        },
    )
    results = {}
    with session(binary, root) as (call, _, __):
        info = call("probe", kind="syntax", target="shared.h")
        ctx = info["context"]
        check(
            ctx["include_dirs"] == ["include"]
            and ctx["defines"] == 1
            and ctx["standard"] == "c++20"
            and info["grammar"] == "cpp"
            and info["status"] == "PASS"
            and info["native_status"] == "UNVERIFIED",
            info,
        )
        results["cpp"] = compile_case(root, [compiler, *flags])
        results["macro_control"] = compile_case(
            root,
            [compiler, *[a.replace("VALUE=7", "VALUE=8") for a in flags]],
            "static assertion failed",
        )
        results["c_control"] = compile_case(
            root,
            [compiler, "-x", "c", "-Iinclude", "-fsyntax-only", "shared.h"],
            "unknown type name",
        )
        write(
            root,
            {
                "compile_commands.json": json.dumps(
                    [row, dict(row, arguments=["cc", "-x", "c", "shared.h"])]
                )
            },
        )
        check(
            "language"
            not in call("probe", kind="syntax", target="shared.h")["context"],
            "ambiguous compile command",
        )
        for strict in [False, True]:
            write(
                root,
                {
                    "ui/tsconfig.json": json.dumps(
                        {
                            "compilerOptions": {
                                "strict": strict,
                                "noEmit": True,
                                "skipLibCheck": True,
                            }
                        }
                    )
                },
            )
            info = call("probe", kind="syntax", target="ui/item.ts")
            check(
                info["context"]["strict"] is strict
                and info["native_status"] == "UNVERIFIED"
                and info["status"] == "PASS",
                info,
            )
            results["strict" if strict else "relaxed"] = compile_case(
                root,
                [*ts, "--project", "ui", "--pretty", "false"],
                "TS2322" if strict else None,
            )
    return results


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        results = compare(args.binary.resolve(), Path(tmp))
    report = {
        "binary_sha256": hashlib.sha256(args.binary.read_bytes()).hexdigest(),
        "exit": results,
    }
    args.out.write_text(json.dumps(report, indent=2) + "\n")
    print(results)
