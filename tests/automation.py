"""End-to-end checks use actual tools and parse receipts from a live stdio server."""

import argparse
import hashlib
import json
import os
import subprocess as sp
import tempfile
import threading
from contextlib import contextmanager
from pathlib import Path


def check(condition, detail):
    if not condition:
        raise RuntimeError(str(detail)[:1800])


@contextmanager
def session(binary, root, policy=None, *, timeout=None, metrics=False):
    env = {k: v for k, v in os.environ.items() if not k.startswith("SLOPGATE_")}
    if policy is not None:
        env['SLOPGATE_POLICY'] = str(policy)
    if metrics:
        env["SLOPGATE_METRICS"] = "1"
    with sp.Popen(
        [binary, "--root", root, "serve"],
        stdin=sp.PIPE,
        stdout=sp.PIPE,
        text=True,
        encoding="utf8",
        env=env,
    ) as p:
        seq = 0
        notices = []

        def send(method, params=None):
            if timeout is None:
                return exchange(method, params)
            expired = threading.Event()

            def terminate():
                expired.set()
                p.kill()

            timer = threading.Timer(timeout, terminate)
            timer.start()
            try:
                return exchange(method, params)
            finally:
                timer.cancel()
                timer.join()
                if expired.is_set():
                    raise TimeoutError(f"MCP {method} exceeded {timeout}s")

        def exchange(method, params):
            nonlocal seq
            seq += 1
            msg = {"jsonrpc": "2.0", "method": method, "params": params or {}}
            if method != "notifications/initialized":
                msg["id"] = seq
            p.stdin.write(json.dumps(msg) + "\n")
            p.stdin.flush()
            if "id" not in msg:
                return
            while True:
                line = p.stdout.readline()
                check(line, "server closed unexpectedly")
                row = json.loads(line)
                if "method" in row:
                    notices.append(row["method"])
                    continue
                check(row.get("id") == seq and "result" in row, row)
                return row["result"]

        def call(name, fail=False, **arguments):
            if name == "begin_task":
                arguments.setdefault("requirements", [arguments["title"]])
                arguments.setdefault("acceptance", ["run tests"])
                arguments.setdefault("scope", [])
            row = send("tools/call", {"name": name, "arguments": arguments})
            check(row["isError"] == fail, row)
            return row["structuredContent"]

        try:
            send(
                "initialize",
                {
                    "clientInfo": {"name": "codex", "version": "1"},
                    "protocolVersion": "2025-11-25",
                    "capabilities": {},
                },
            )
            send("notifications/initialized")
            yield call, send, notices
        finally:
            p.stdin.close()
            p.wait(timeout=12)


def write(root, files):
    for name, data in files.items():
        path = root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data.encode("utf8"))


def projects(binary, root):
    write(
        root,
        {
            "ui/package.json": '{"scripts":{"test":"vitest"}}',
            "api/pyproject.toml": "[tool.pytest.ini_options]\n",
            "api/uv.lock": "one",
            "api/a.py": "value=1\n",
            "api/tests/test_price.py": "from api.a import value\ndef test_value():\n    assert value > 0\n",
            "tsconfig.json": '{"compilerOptions":{"strict":false}}',
            "api/tsconfig.json": '{// nested\n"compilerOptions":{"strict":true,"target":"ES2020",},}',
            "api/a.ts": "let value:number=1;",
            "lib.h": "namespace api { int value(); }\n",
            "compile_commands.json": json.dumps(
                [
                    {
                        "file": "lib.cpp",
                        "directory": ".",
                        "arguments": [
                            "clang++",
                            "-std=c++20",
                            "-Iinc",
                            "-DSECRET=never_print",
                        ],
                    }
                ]
            ),
        },
    )
    with session(binary, root) as (call, send, notices):
        check(len(send("tools/list")["tools"]) == 10, "catalog")
        hidden = call("probe", kind="specialist", target="list")["available"]
        check("recover_batch" in hidden, hidden)
        call(
            "probe",
            kind="specialist",
            target="recover_batch",
            journal_sha256="bad",
            fail=True,
        )
        check(len(send("tools/list")["tools"]) == 10, "invalid escalation")
        call("probe", kind="specialist", target="recover_batch")
        check(
            len(send("tools/list")["tools"]) == 11
            and notices == ["notifications/tools/list_changed"],
            notices,
        )
        call("recover_batch", fail=True)
        original = b"value=1\n"
        changed = b"value=9\n"
        journal = root / ".slopgate/batch.json"

        def digest(data):
            return hashlib.sha256(data).hexdigest()

        saved = json.dumps(
            [
                {
                    "path": "api/a.py",
                    "before": digest(original),
                    "after": digest(changed),
                    "text": original.decode(),
                }
            ]
        ).encode()
        journal.write_bytes(saved)
        (root / "api/a.py").write_bytes(changed)
        call("recover_batch", journal_sha256="wrong", fail=True)
        check(
            (root / "api/a.py").read_bytes() == changed and journal.exists(),
            "unguarded recovery",
        )
        restored = call("recover_batch", journal_sha256=digest(saved))
        check(
            restored["restored"] == ["api/a.py"]
            and (root / "api/a.py").read_bytes() == original
            and not journal.exists(),
            restored,
        )
        cmd = call("probe", kind="project", target="api/deleted.py")["suggested_suite"]
        check(cmd["argv"] == ["python", "-m", "pytest", "-q", "./api"], cmd)
        check(
            call("probe", kind="project", target="ui/new.js")["suggested_suite"]
            is None,
            "unknown script",
        )
        check(
            "suggested_suite"
            not in call("begin_task", title="mixed", read=["api/a.py", "ui/new.js"]),
            "ambiguous",
        )
        info = call("probe", kind="syntax", target="lib.h")
        check(
            info["grammar"] == "cpp"
            and info["context"]["include_dirs"] == ["inc"]
            and "never_print" not in str(info),
            info,
        )
        check(
            call("probe", kind="syntax", target="api/a.ts")["context"]["strict"]
            is True,
            "nearest tsconfig",
        )
        started = call(
            "begin_task", title="check", acceptance=["run tests"], scope=["api/a.py"]
        )
        check(started["suggested_suite"] == cmd, started)
        fresh = call(
            "patch_exact",
            path="api/a.py",
            search="1",
            replace="3",
            expected_hash="old",
            fail=True,
        )
        check(
            fresh["review_before_retry"][0]["expected_hash"]
            == hashlib.sha256(b"value=1\n").hexdigest()
            and (root / "api/a.py").read_bytes() == b"value=1\n",
            fresh,
        )
        write(
            root,
            {
                "api/tests/test_price.py": "from api.a import value\ndef test_value():\n    assert value == 2\n"
            },
        )
        red = call("run_smart", argv=cmd["argv"])
        check(red["status"] == "FAIL" and red["test_failed"] == 1, red)
        call(
            "patch_exact",
            path="api/a.py",
            expected_hash=fresh["review_before_retry"][0]["expected_hash"],
            search="value=1",
            replace="value=2",
        )
        result = call("run_smart", argv=cmd["argv"], verify=True, finish=True)
        check(result.get("finish", {}).get("status") == "PASS", result)
    with session(binary, root) as (call, send, _):
        check(len(send("tools/list")["tools"]) == 10, "session leakage")

        def remembered():
            return call("probe", kind="project", target="api/a.py")["suggested_suite"][
                "previously_accepted"
            ]

        check(remembered(), "missing hint")
        write(root, {"api/uv.lock": "two"})
        check(not remembered(), "stale lockfile hint")


def native(binary, root, lang, argv, source, test, before, body, extra):
    write(root, {source: before, **extra})
    if lang == "cargo":
        sp.run(["cargo", "generate-lockfile", "--offline"], cwd=root, check=True)
    with session(binary, root) as (call, _, __):
        call(
            "begin_task",
            title="correct price",
            strict_repair=True,
            required_suites=[argv],
            acceptance=["price must equal two"],
        )
        write(root, {test: body})
        red = call("run_smart", argv=argv, full=True, timeout_ms=90000)
        check(
            red.get("status") == "FAIL" and red.get("failing_tests"),
            (
                lang,
                red.get("stdout_preview"),
                red.get("stderr_preview"),
                red.get("status"),
            ),
        )
        write(root, {source: before.replace("1", "2")})
        green = call("run_smart", argv=argv, full=True, timeout_ms=90000)
        check(
            green.get("status") == "PASS"
            and green.get("reproductions") == 2
            and green.get("test_passed") == 1,
            (
                lang,
                green.get("reason"),
                green.get("stderr_preview"),
                green.get("stdout_preview"),
            ),
        )
        write(
            root,
            {
                test: body.replace("== 2", "> 0")
                .replace("!= 2", "< 0")
                .replace("price(), 2", "price(), price()")
            },
        )
        bad = call("run_smart", argv=argv, full=True, timeout_ms=90000)
        check(
            bad.get("status") == "UNVERIFIED"
            and bad.get("reproductions") == 0
            and bad.get("test_passed") == 1,
            (lang, bad),
        )


CASES = [
    (
        "node",
        "node --test --test-reporter=tap price.test.js",
        "price.js",
        "price.test.js",
        "module.exports=()=>1;\n",
        "const test=require('node:test'); const assert=require('node:assert/strict'); const price=require('./price');\ntest('price',()=>assert.equal(price(), 2));\n",
        {},
    ),
    (
        "go",
        "go test -json -count=1",
        "price.go",
        "price_test.go",
        "package price\nfunc Price() int { return 1 }\n",
        'package price\nimport "testing"\nfunc TestPrice(t *testing.T){ if got:=Price(); got != 2 {t.Errorf("got %d want 2",got)} }\n',
        {"go.mod": "module example.com/price\n\ngo 1.21\n"},
    ),
    (
        "cargo",
        "cargo test --offline --locked --test price",
        "src/lib.rs",
        "tests/price.rs",
        "pub fn price()->u32{1}\n",
        "use pricing::price;\n#[test] fn exact_price(){assert!(price() == 2);}\n",
        {
            "Cargo.toml": '[package]\nname="pricing"\nversion="0.1.0"\nedition="2021"\n[workspace]\n'
        },
    ),
    (
        "java",
        "java -ea PriceTest.java",
        "Price.java",
        "PriceTest.java",
        "class Price {static int price(){return 1;}}\n",
        'class PriceTest { public static void main(String[] args) {System.out.println("TAP version 13\\n1..1\\n# Subtest: price"); assert Price.price() == 2; System.out.println("ok 1 - price");}}\n',
        {},
    ),
]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--out", type=Path)
    parser.add_argument("--only", nargs="+")
    args = parser.parse_args()
    binary = args.binary.resolve()
    result = {
        "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
        "checks": {},
    }
    for name in ["projects"] + [row[0] for row in CASES]:
        if args.only and name not in args.only:
            continue
        try:
            with tempfile.TemporaryDirectory(prefix="sg-automation-") as tmp:
                if name == "projects":
                    projects(binary, Path(tmp))
                else:
                    lang, cmd, *rest = next(row for row in CASES if row[0] == name)
                    native(binary, Path(tmp), lang, cmd.split(), *rest)
            result["checks"][name] = "PASS"
        except (RuntimeError, ValueError, OSError, sp.SubprocessError, KeyError) as exc:
            result["checks"][name] = "FAIL"
            print(name, str(exc)[:1000], flush=True)
        print(name, result["checks"][name], flush=True)
    if args.out:
        args.out.write_text(json.dumps(result, indent=2) + "\n")
    check(result["checks"] and set(result["checks"].values()) == {"PASS"}, result)


if __name__ == "__main__":
    main()
