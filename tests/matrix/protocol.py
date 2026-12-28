"""Black-box protocol drills against a real executable."""

from collections import Counter
from functools import partial
import json
import subprocess as sp
import time
from core import bench, verify, checked, tool


def frame(i, method, **params):
    return (
        json.dumps({"jsonrpc": "2.0", "id": i, "method": method, "params": params})
        + "\n"
    )


def request(i, name, **args):
    return frame(
        i,
        "tools/call",
        name=name,
        arguments=args,
        _meta={"io.modelcontextprotocol/protocolVersion": "2026-07-28"},
    )


def command(root):
    return [str(bench.BINARY), "--root", str(root), "serve"]


def protocol(root):
    source = root / "source.txt"
    source.write_text("untouched")
    stream = (
        "{\n"
        + frame(1, "tools/list")
        + frame(2, "initialize", protocolVersion="2025-11-25")
    )
    stream += (
        frame(3, "tools/list")
        + '{"jsonrpc":"2.0","method":"notifications/initialized"}\n'
    )
    stream += frame(4, "tools/list") + request(
        5, "inspect", path="source.txt", start=4294967296
    )
    stream += request(
        6,
        "patch_exact",
        path="source.txt",
        expected_hash="no",
        search="untouched",
        replace="changed",
    )
    stream += request(
        7, "run_smart", argv=["python", "-c", "open('unauthorized','w').close()"]
    ).replace('"id": 7, ', "")
    stream += ("x" * 2500100) + "\n" + frame(8, "ping")
    rows = [
        json.loads(s)
        for s in checked(root, command(root), input_text=stream).splitlines()
    ]
    # Read, write and ping requests can finish on different workers.
    verify(
        Counter(r["id"] for r in rows) == Counter([None, 1, 2, 3, 4, 5, 6, None, 8]),
        "missing or extra frames",
    )
    replies = {r["id"]: r for r in rows if r["id"] is not None}
    verify(
        sorted(r["error"]["code"] for r in rows if r["id"] is None) == [-32700, -32600]
        and replies[1]["error"]["code"] == -32022
        and replies[3]["error"]["code"] == -32600,
        "error codes",
    )
    verify(
        replies[5]["result"]["isError"] and replies[6]["result"]["isError"], "arguments"
    )
    verify(
        source.read_text() == "untouched" and not (root / "unauthorized").exists(),
        "notification executed",
    )
    return dict(frames=len(rows))


def cancellation(root):
    start = time.monotonic()
    with sp.Popen(
        command(root),
        cwd=root,
        stdin=sp.PIPE,
        stdout=sp.PIPE,
        stderr=sp.PIPE,
        text=True,
    ) as proc:
        proc.stdin.write(
            request(
                1,
                "run_smart",
                argv=[
                    "python",
                    "-c",
                    "from pathlib import Path;import time;Path('running').touch();time.sleep(12);Path('late').touch()",
                ],
            )
        )
        proc.stdin.flush()
        while not (root / "running").exists() and time.monotonic() - start < 5:
            time.sleep(0.025)
        verify((root / "running").exists(), "command did not start")
        cancel = '{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":1}}\n'
        try:
            out, err = proc.communicate(cancel + frame(2, "ping"), timeout=6)
        except sp.TimeoutExpired:
            proc.kill()
            proc.communicate()
            raise ValueError("server ignored cancellation")
    verify(
        not (root / "late").exists() and not err and json.loads(out)["id"] == 2,
        "cancellation or protocol recovery",
    )
    return dict(ping=True, cancelled=True)


def pagination(root):
    data = "日本語" * 1350
    (root / "long.txt").write_text(data, encoding="utf8")
    seen = set()
    text = ""
    kwargs = {}
    for _ in range(10):
        row = bench.call(root, "inspect", path="long.txt", **kwargs)
        verify(len(row["text"].encode()) <= 3200, "source budget")
        text += row["text"]
        cursor = row.get("cursor")
        if not cursor:
            break
        verify(cursor not in seen, "cursor did not advance")
        seen.add(cursor)
        kwargs["cursor"] = cursor
    verify(text == data, "UTF-8 page corruption")
    (root / "long.txt").write_text("changed")
    try:
        bench.call(root, "inspect", path="long.txt", **kwargs)
    except RuntimeError as err:
        verify("stale_cursor" in str(err), "wrong stale cursor reason")
    else:
        raise ValueError("accepted stale cursor")
    return dict(pages=1 + len(seen), bytes=len(text.encode()))


def logs(root):
    secret = "not_a_real_credential_1234567"
    argv = [
        "python",
        "-c",
        f"print('A'*4084+' password={secret}');print('-----BEGIN PRIVATE KEY-----');print('{secret}');print('-----END PRIVATE KEY-----');print('done')",
    ]
    result = bench.call(root, "run_smart", argv=argv)
    verify(result["exit"] == 0, "command failed")
    sections = [
        dict(byte_start=4095, byte_len=60),
        dict(start_line=2, count=3),
        dict(start_line=0, count=8),
    ]
    for section in sections:
        block = bench.call(root, "read_log", log_id=result["id"], **section)
        verify("credential_123" not in str(block), "secret was returned")
    return dict(pages=len(sections))


def runner(root, name):
    import hashlib
    from core import replace

    # The assertion stays outside the edited file. Run red and green with identical selection.
    if name == "node":
        test = "actual.test.js"
        oracle = "const test=require('node:test'),assert=require('node:assert'),add=require('./add');test('sum',()=>assert.strictEqual(add(3,5),8));"
        file, code = "add.js", "module.exports=(x,y)=>x-y;\n"
        argv = ["node", "--test", "--test-reporter=tap"]
    elif name == "go":
        (root / "go.mod").write_text("module sample.test/example\n\ngo 1.22\n")
        test, oracle = (
            "total_test.go",
            'package sample\nimport "testing"\nfunc TestValue(t *testing.T){if Add(3,5)!=8{t.Error("sum")}}\n',
        )
        file, code = (
            "total.go",
            "package sample\nfunc Add(x,y int) int { return x-y }\n",
        )
        argv = ["go", "test", "-json", "-count=1", "./..."]
    elif name == "cargo":
        (root / "Cargo.toml").write_text(
            '[package]\nname="arithmetic"\nversion="0.0.1"\nedition="2021"\n'
        )
        (root / "src").mkdir()
        (root / "tests").mkdir()
        test, oracle = (
            "tests/sum.rs",
            "#[test] fn sum(){ assert_eq!(arithmetic::add(3,5),8); }\n",
        )
        file, code = "src/lib.rs", "pub fn add(x:i32,y:i32)->i32{x-y}\n"
        argv = ["cargo", "test", "--offline"]
        if not tool("cargo"):
            raise FileNotFoundError("cargo")
    elif name in ("ctest", "pytest", "unittest"):
        test = "test_sum.py"
        oracle = "import unittest\nfrom total import add\nclass TestSum(unittest.TestCase):\n def test_sum(self): self.assertEqual(add(3,5),8)\n"
        file, code = "total.py", "def add(x,y): return x-y\n"
        if name == "ctest":
            (root / "CTestTestfile.cmake").write_text(
                'add_test(real "'
                + str(tool("python")).replace("\\", "/")
                + '" "-B" "-m" "unittest" "test_sum")\n'
            )
            (root / ".slopgateignore").write_text("Testing/\n")
            argv = ["ctest", "--output-on-failure"]
        else:
            argv = ["python", "-m", name]
            if name == "pytest":
                from core import run

                if run(root, ["python", "-m", "pytest", "--version"]).returncode:
                    raise FileNotFoundError("python -m pytest")
                argv.append("-q")
    else:
        raise ValueError("unknown runner")
    if not tool(argv[0]):
        raise FileNotFoundError(name)
    (root / file).write_text(code)
    (root / test).write_text(oracle)
    if name == "cargo":
        checked(root, ["cargo", "generate-lockfile", "--offline"])
    digest = hashlib.sha256((root / test).read_bytes()).hexdigest()
    red = bench.call(root, "run_smart", argv=argv)
    verify(
        red["status"] == "FAIL" and red["exit"] and not red.get("test_passed"),
        "failure accepted or missing",
    )
    # Require a real assertion failure. An import error or unavailable compiler cannot satisfy red.
    excerpt = str(red.get("stderr_preview", "")) + str(red.get("stdout_preview", ""))
    if name == "ctest":
        detail = (root / "Testing/Temporary/LastTest.log").read_text(errors="replace")
        verify("AssertionError: -2 != 8" in detail, "missing ctest assertion")
    else:
        marker = {
            "go": "sum",
            "node": "ERR_ASSERTION",
            "cargo": "assertion",
            "unittest": "AssertionError",
            "pytest": "AssertionError",
        }[name]
        if marker not in excerpt:
            excerpt += str(bench.call(root, "read_log", log_id=red["id"], count=60))
            excerpt += str(
                bench.call(
                    root, "read_log", log_id=red["id"], stream="stderr", count=60
                )
            )
        verify(marker in excerpt, "no assertion in red " + excerpt[-160:])
    replace(root, file, "x-y", "x+y")
    green = bench.call(root, "run_smart", argv=argv)
    verify(
        green["status"] == "PASS" and green.get("test_passed") == 1,
        "bad green " + str(green)[:250],
    )
    verify(
        hashlib.sha256((root / test).read_bytes()).hexdigest() == digest, "test changed"
    )
    return dict(
        tests=green["test_passed"],
        failed_exit=red["exit"],
        test_sha256=digest,
        argv=argv,
    )


def freshness(root):
    file = root / "calc.py"
    file.write_text("def twice(x): return x\n")
    (root / "test_calc.py").write_text("import unittest\n")

    def call(tz, tool_name, **args):
        stream = request(1, tool_name, **args)
        return json.loads(
            checked(root, command(root), input_text=stream, env={"TZ": tz})
        )["result"]

    start = call(
        "UTC",
        "begin_task",
        title="repair",
        requirements=["double input"],
        acceptance=["tests pass"],
        scope=["calc.py", "test_calc.py"],
    )
    verify(not start["isError"], "begin failed")
    (root / "test_calc.py").write_text(
        "import unittest\nfrom calc import twice\nclass Test(unittest.TestCase):\n    def test_both(self): self.assertEqual([twice(0),twice(-2)],[0,-4])\n"
    )
    file.write_text("def twice(x): return x*2\n")
    suite = ["python", "-m", "unittest"]
    green = call("UTC", "run_smart", argv=suite, verify=True)
    verify(
        green["structuredContent"]["status"] == "PASS",
        "no valid suite evidence "
        + str(
            green["structuredContent"].get("verification", green["structuredContent"])
        )[:240],
    )
    verify(call("GMT+5", "finish_task")["isError"], "stale environment accepted")
    verify(not call("UTC", "finish_task")["isError"], "current environment rejected")
    return {"detected": "timezone drift", "stable_environment": "PASS"}


def pytest_replay(root):
    from core import run

    if run(root, ["python", "-I", "-m", "pytest", "--version"]).returncode:
        raise FileNotFoundError("pytest")
    argv = ["python", "-m", "pytest", "-q"]

    def start(source):
        (root / "price.py").write_text(source)
        (root / "test_price.py").write_text("from price import fee\n")
        bench.call(
            root,
            "begin_task",
            title="waive fee",
            scope=["price.py", "test_price.py"],
            acceptance=["inclusive threshold"],
            requirements=["zero at 50"],
            required_suites=[argv],
            strict_repair=True,
        )
        (root / "test_price.py").write_text(
            "from price import fee\ndef test_boundary():\n    assert [fee(i) for i in (49,50,51)] == [7,0,0]\n"
        )
        (root / "price.py").write_text("def fee(x):\n    return 0 if x>=50 else 7\n")
        return bench.call(root, "run_smart", argv=argv, verify=True, finish=True)

    # Both changes pass on the edited tree. Only one reproduces an assertion.
    error = start("def fee(x):\n    raise ValueError('bad input')\n")
    verify(
        error["status"] == "UNVERIFIED" and error.get("finish") is None,
        "exception credited as assertion " + str(error)[:220],
    )
    result = start("def fee(x):\n    return 0 if x>50 else 7\n")
    verify(
        result["status"] == "PASS"
        and result["reproductions"] == 2
        and result["finish"]["status"] == "PASS",
        "pytest replay " + str(result)[:380],
    )
    return dict(
        assertion_reproductions=result["reproductions"],
        exception_rejected=True,
        mutations=result["mutants_detected"],
    )


def jobs():
    return [
        ("protocol", f.__name__, f)
        for f in (protocol, cancellation, pagination, logs, freshness, pytest_replay)
    ] + [
        ("runner", n, partial(runner, name=n))
        for n in ["node", "go", "ctest", "cargo", "pytest", "unittest"]
    ]
