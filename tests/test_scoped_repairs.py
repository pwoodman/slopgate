"""Run against a built server. Never execute the generated source."""
import ast
import hashlib
import json
import subprocess
import sys
import tempfile
from pathlib import Path

from automation import session


def check_read_cost(binary):
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        path = root / "a.py"
        path.write_bytes(b"def f():\n    return 1\n")
        (root / "b.py").write_bytes(b"print('second')\n")
        with session(binary, root, timeout=40) as (call, _, _):
            first = call("inspect", path="a.py")
            call("inspect", path="b.py")
            again = call("inspect", path="a.py")
            assert "text" not in again and again["expected_hash"] == first["expected_hash"], again
            assert call("inspect", path="a.py", full=True)["text"] == first["text"]
            call("inspect", path="a.py", also=["b.py"])
            refreshed = call("inspect", path="a.py", also=["b.py"], full=True)
            assert refreshed["related"][0]["text"] == "print('second')", refreshed
            assert call("inspect", path="a.py", start=2)["text"] == "    return 1"
            path.write_bytes(b"def f():\n    return 2\n")
            assert "return 2" in call("inspect", path="a.py")["text"]
            versions = call("inspect", path="a.py", also=["b.py"], full=True, versions_only=True)
            for entry, name in zip([versions, *versions["related"]], ["a.py", "b.py"], strict=True):
                assert set(entry) - {"related"} == {"path", "expected_hash", "redacted"}, entry
                assert entry["path"] == name and not entry["redacted"]
                assert entry["expected_hash"] == hashlib.sha256((root / name).read_bytes()).hexdigest()
            for extra in ({"start": 1}, {"also": [".slopgate/task.json"]}, {"also": ["../outside"]}):
                call("inspect", path="a.py", full=True, versions_only=True, fail=True, **extra)
            for _ in range(2):
                call("inspect", path="a.py", cursor="invalid", fail=True)
        with session(binary, root, timeout=40) as (call, _, _):
            assert "return 2" in call("inspect", path="a.py")["text"]
    print("PASS second-read reuse, explicit refresh and grouped hash-only checks")


def check_graph(binary):
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        (root / "pkg").mkdir()
        (root / "pkg/fees.py").write_text("def total(x):\n    return x + 2\n", encoding="utf-8")
        (root / "pkg/api.py").write_text(
            "from .fees import total as price\ndef wrap(x):\n    return price(x)\n", encoding="utf-8")
        test = root / "check.py"
        test.write_text("import pkg.api as api\ndef test_public():\n    assert api.wrap(2) == 3\n", encoding="utf-8")
        with session(binary, root, timeout=40) as (call, _, _):
            for path, owner, destination in [
                ("check.py", "test_public", "pkg.api.wrap"),
                ("pkg/api.py", "wrap", "pkg.fees.total"),
            ]:
                page = call("inspect", path=path, full=True, call_graph=True)
                assert page["call_graph"] == dict(
                    partial=False, edges=[dict(line=3, **{"from": owner, "to": destination})]), page
                assert page["expected_hash"] == hashlib.sha256((root / path).read_bytes()).hexdigest()
            assert "call_graph" not in call("inspect", path="check.py", full=True)
            call("inspect", path="check.py", full=True, call_graph=True, start=1, fail=True)
            test.write_text("from pkg.fees import total\ndef test_public():\n    assert total(2) == 3\n", encoding="utf-8")
            trace = 'File "check.py", line 3, in test_public\n    assert total(2) == 3\nAssertionError: 4 != 3'
            report = call("probe", kind="repair", target="pkg/fees.py", caller="check.py",
                          sample=trace, detail="focused", full=True)
            assert report["caller_hash"] == hashlib.sha256(test.read_bytes()).hexdigest(), report
    print("PASS opt-in, versioned Python call graph and repair caller hash")


def check_lines(binary):
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp) / "project"
        root.mkdir()
        path = root / "distance.py"
        old = b"def distance(a, b):\n    if a >= b:\n        return a - b\n    return a - b\n"
        path.write_bytes(old)
        intent = ["Preserve the result when a >= b"]
        with session(binary, root, timeout=40) as (call, _, _):
            page = call("inspect", path=path.name, full=True)
            assert "approved_python_suite" not in page
            args = dict(path=path.name, expected_hash=page["expected_hash"])
            for edit in (
                dict(line=2, symbol="distance", body="return abs(a, b)"),
                dict(line=4, symbol="distance", body="return b - a\n    return 0"),
                dict(line=1, body="return 4"),
                dict(line=4, symbol="other", body="return 4"),
            ):
                call("patch_exact", **args, fail=True,
                     scoped=dict(invariants_to_preserve=intent, edits=[edit]))
                assert path.read_bytes() == old
            call("patch_exact", **args, scoped=dict(invariants_to_preserve=intent,
                 edits=[dict(line=4, body="return b - a")]))
            assert path.read_bytes() == old[:-len(b"a - b\n")] + b"b - a\n"
            ast.parse(path.read_bytes())
        nested = b"def outer():\n    def inside():\n        return 1\n    return inside()\n"
        path.write_bytes(nested)
        with session(binary, root, timeout=40) as (call, _, _):
            call("patch_exact", path=path.name, expected_hash=hashlib.sha256(nested).hexdigest(),
                 scoped=dict(invariants_to_preserve=intent, edits=[dict(line=3, body="return 2")]),
                 fail=True)
            assert path.read_bytes() == nested
        test = ["python", "-m", "unittest", "check_api"]
        subprocess.run([binary, "--root", root, "init"], check=True, capture_output=True)
        defaults = json.loads((root / ".slopgate/policy.json").read_bytes())
        for inside, commands, expected in (
            (False, [test], test), (True, [test], None), (False, [test, ["pytest"]], None),
            (False, [["python", "-c", "pass"]], None), (False, [], None),
        ):
            policy = (root if inside else root.parent) / "policy.json"
            policy.write_text(json.dumps(dict(defaults, allowed_commands=commands)))
            with session(binary, root, policy=policy, timeout=40) as (call, _, _):
                page = call("inspect", path=path.name, full=True)
                assert page.get("approved_python_suite") == expected, page
        # Only run the fixed fixture below. The malformed proposals above must
        # never reach the interpreter.
        path.write_bytes(old)
        helper = Path(__file__).resolve().parents[1] / "install/slopgate_examples.py"
        (root / helper.name).write_bytes(helper.read_bytes())
        (root / "check_api.py").write_text(
            "import sys, unittest\nsys.dont_write_bytecode = True\n"
            "from slopgate_examples import check_examples\nfrom distance import distance\n"
            "class Check(unittest.TestCase):\n"
            "    def test_both_orders(self):\n"
            "        check_examples(distance, [((2, 5), 3), ((5, 2), 3)],\n"
            "                       vary=lambda args, result: [((args[0]+10, args[1]+10), result)])\n"
        )
        policy = root.parent / "policy.json"
        policy.write_text(json.dumps(dict(defaults, allowed_commands=[test])))
        with session(binary, root, policy=policy, timeout=40) as (call, send, _):
            page = call("inspect", path=path.name, full=True)
            argv = page["approved_python_suite"]
            failed = send("tools/call", dict(name="run_smart",
                          arguments=dict(argv=argv, full=True)))["structuredContent"]
            assert failed["outcome"] == "assertion_failure", failed
            trace = json.loads(failed["stdout_preview"].strip().removeprefix("SLOPGATE_EXAMPLES "))
            assert trace["hash"] == page["expected_hash"] and trace["count"] == 4
            assert trace["rows"][0]["path"] == [2, 4] and trace["candidate"] == "return b - a"
            call("patch_exact", path=path.name, expected_hash=page["expected_hash"],
                 scoped=dict(invariants_to_preserve=intent,
                             edits=[dict(line=4, body="return b - a")]))
            passed = call("run_smart", argv=argv, full=True)
            assert passed["outcome"] == "tests_passed" and passed["test_passed"] == 1
            updated = json.loads(passed["stdout_preview"].strip().removeprefix("SLOPGATE_EXAMPLES "))
            assert updated["hash"] == hashlib.sha256(path.read_bytes()).hexdigest()
            assert updated["hash"] != trace["hash"] and "candidate" not in updated
    print("PASS syntax before write, unambiguous line resolution and trusted test discovery")


def check(binary):
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        module = root / "example.py"
        source = '''class A:
    @staticmethod
    def read(x: int = 1):
        """Keep this documentation."""
        return x

class B:
    def read(self):
        return None

    def other(self,
              value=1):
        return None
'''
        original = source.replace("\n", "\r\n").encode()
        module.write_bytes(original)
        digest = hashlib.sha256(original).hexdigest()
        with session(binary, root, timeout=40) as (call, send, _):
            call("begin_task", title="Scoped repair", scope=[module.name])
            prompts = send("prompts/list")
            assert prompts["ttlMs"] == 0 and prompts["cacheScope"] == "private"
            page = call("inspect", path=module.name, symbol="B.read", full=True)
            assert page["symbol"] == "B.read" and page["from"] == 8
            assert page["functions"] == ["A.read", "B.read", "B.other"]
            assert page["body_ranges"] == [
                dict(symbol="A.read", line=5, end=5),
                dict(symbol="B.read", line=9, end=9),
                dict(symbol="B.other", line=13, end=13),
            ]
            problem = call("inspect", path=module.name, symbol="read", fail=True)
            assert problem["code"] == "ambiguous_symbol"
            assert "A.read" in problem["message"] and "B.read" in problem["message"]
            assert call("inspect", path=module.name, symbol="other")["from"] == 11
            args = dict(path=module.name, expected_hash=digest)
            intent = ["Keep the optional argument and existing documentation"]
            statement = dict(symbol="A.read", line=5, body="return x + 1")
            for scoped in (
                dict(edits=[statement]),
                dict(edits=[statement], invariants_to_preserve=["    "]),
                dict(edits=[dict(statement, line=0)], invariants_to_preserve=intent),
                dict(edits=[dict(statement, line=4)], invariants_to_preserve=intent),
                dict(edits=[dict(statement, body="pass\n"*30)], invariants_to_preserve=intent),
                dict(edits=[statement, statement], invariants_to_preserve=intent),
                dict(edits=[statement, dict(statement, symbol="B.read", line=9, body="if x:")],
                     invariants_to_preserve=intent),
            ):
                call("patch_exact", fail=True, **args, scoped=scoped)
                assert module.read_bytes() == original
            for extra in (
                dict(search="return x", replace="return x"),
                dict(hunks=[dict(search="return x", replace="return x")]),
                dict(body_only=True, search="return x", replace="return 42"),
                dict(body_only=True, symbol="A.read", replace="def read(x):\n    return x"),
                dict(body_only=True, symbol="A.read", replace="return 3\nclass Escape:\n    pass"),
                dict(body_only=True, symbol="A.read", replace="return 3", also=[
                    dict(**args, symbol="B.read", replace="if invalid:")]),
            ):
                call("patch_exact", fail=True, **args, **extra)
                assert module.read_bytes() == original
            edits = dict(**args, body_only=True, symbol="A.read",
                         replace="if x:\n    return x + 1\nreturn 0",
                         also=[dict(**args, symbol="B.read", replace="def read(self):\n    return A.read()")])
            call("patch_exact", **edits, dry_run=True)
            assert module.read_bytes() == original
            call("patch_exact", **edits)
            result = module.read_bytes()
            assert b"\n" not in result.replace(b"\r\n", b"")
            parsed = ast.parse(result)
            changed = parsed.body[0].body[0]
            assert changed.decorator_list and changed.args.defaults[0].value == 1
            assert ast.get_docstring(changed) == "Keep this documentation."
            assert ast.unparse(parsed.body[1].body[0].body[-1]) == "return A.read()"
            assert ast.unparse(parsed.body[1].body[1].body[-1]) == "return None"
            call("patch_exact", **edits, fail=True)
            assert module.read_bytes() == result
            # Continuation lines in a method signature are already indented
            # relative to the file. Preserve their exact bytes on body edits.
            call("patch_exact", path=module.name, symbol="B.other", body_only=True,
                 expected_hash=hashlib.sha256(result).hexdigest(), replace="return value")
            assert module.read_bytes() == result.replace(b"return None", b"return value")
            before = module.read_bytes()
            edits = dict(
                path=module.name, expected_hash=hashlib.sha256(before).hexdigest(),
                scoped=dict(invariants_to_preserve=intent, edits=[
                    dict(statement, line=6, body="v = x + 2\nreturn v"),
                    dict(symbol="B.other", line=15, body="return value + 1"),
                ]))
            call("patch_exact", **edits)
            assert module.read_bytes() == before.replace(
                b"return x + 1", b"v = x + 2\r\n            return v"
            ).replace(b"return value", b"return value + 1")
            call("patch_exact", **edits, fail=True)
    print("PASS discovery, qualified names, ambiguity, no-ops, atomic body edits, dry run, CRLF and stale hash")


def check_staging(binary):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp) / "project"
        root.mkdir()
        subprocess.run([binary, "--root", root, "init"], check=True, capture_output=True)
        policy = root.parent / "trusted.json"
        defaults = json.loads((root / ".slopgate/policy.json").read_bytes())
        argv = ["python", "-m", "unittest", "check_api"]
        policy.write_text(json.dumps(dict(defaults, allowed_commands=[argv])))
        path = root / "price.py"
        original = b"def price(n):\r\n    if n < 3:\r\n        return n + 1\r\n    return n - 1\r\n"
        path.write_bytes(original)
        caller = root / "check_api.py"
        caller.write_text("import unittest\nfrom price import price\nclass Public(unittest.TestCase):\n"
                          "    def test_small(self): self.assertEqual(price(1), 0)\n"
                          "    def test_large(self): self.assertEqual(price(5), 6)\n")
        with session(binary, root, policy, timeout=60) as (call, _, _):
            pin = dict(path=caller.name, hash=hashlib.sha256(caller.read_bytes()).hexdigest())
            stage = dict(argv=argv, inputs=[pin], require_isolation=False)
            edits = [dict(line=3, body="return n - 1"), dict(line=4, body="return n + 1")]
            def submit(changes, spec, fail=False):
                return call("patch_exact", full=True, path=path.name, fail=fail,
                            expected_hash=hashlib.sha256(original).hexdigest(),
                            scoped=dict(stage=spec, edits=changes,
                                        invariants_to_preserve=["Preserve both price branches"]))
            for bad in (dict(stage, require_isolation=True), dict(stage, argv=["pytest"]),
                        dict(stage, inputs=[dict(pin, hash="0" * 64)])):
                submit(edits, bad, fail=True)
                assert path.read_bytes() == original
            partial = submit(edits[:1], stage)
            assert partial["status"] == "REJECTED" and partial["evaluation"]["improved"], partial
            assert path.read_bytes() == original
            result = submit(edits, stage)
            assert result["staged"] and result["after_hash"] == hashlib.sha256(path.read_bytes()).hexdigest()
            assert path.read_bytes() == b"def price(n):\r\n    if n < 3:\r\n        return n - 1\r\n    return n + 1\r\n"
            submit(edits, stage, fail=True)
    print("PASS pinned inputs, policy, isolation, staged partial and complete CRLF batch")


def check_interactions(binary):
    """Both candidates fix the visible example. Only one preserves locked behavior."""
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp) / "project"
        root.mkdir()
        subprocess.run([binary, "--root", root, "init"], check=True, capture_output=True)
        policy = root.parent / "trusted.json"
        defaults = json.loads((root / ".slopgate/policy.json").read_bytes())
        argv = ["python", "-m", "unittest", "check_api", "check_behavior"]
        policy.write_text(json.dumps(dict(defaults, allowed_commands=[argv])))
        path = root / "box.py"
        original = b"""class Box:
    def __init__(self):
        self.value = None
        self.locked = False
    def put(self, n):
        if self.locked: raise RuntimeError('locked')
        if self.value is not None: raise ValueError(n)
        self.value = n
    def lock(self):
        self.locked = True
"""
        path.write_bytes(original)
        helper = Path(__file__).resolve().parents[1] / "install/behavior_cases.py"
        (root / helper.name).write_bytes(helper.read_bytes())
        (root / "check_api.py").write_text("""import unittest
from box import Box
class Public(unittest.TestCase):
    def test_overflow(self):
        b = Box()
        b.put(1)
        with self.assertRaises(OverflowError): b.put(2)
""")
        (root / "check_behavior.py").write_text("""from box import Box
from behavior_cases import interaction_suite, raised, returned
def transition(state, action):
    value, locked = state
    if action == "lock": return (value, True), returned(None)
    if locked: return state, raised(RuntimeError, "locked")
    if value is not None: return state, raised(OverflowError, action)
    return (action, False), returned(None)
Interactions = interaction_suite(host=__name__, make=Box, initial=(None, False),
    model=lambda: transition, observe=lambda b: (b.value, b.locked),
    apply=lambda b, n: b.lock() if n == "lock" else b.put(n),
    alphabet=(3, "lock"), prefixes=((), (4, "lock")), recovery=(5,))
""")
        pins = [dict(path=f.name, hash=hashlib.sha256(f.read_bytes()).hexdigest())
                for f in root.glob("*.py") if f != path]
        spec = dict(inputs=pins, argv=argv, require_isolation=False)
        with session(binary, root, policy, timeout=60) as (call, _, _):
            def submit(lines):
                return call("patch_exact", full=True, path=path.name,
                            expected_hash=hashlib.sha256(original).hexdigest(),
                            scoped=dict(stage=spec, edits=[dict(line=6, end=7, body="\n".join(lines))],
                                        invariants_to_preserve=["Locked boxes reject all writes"]))

            guards = ["if self.locked: raise RuntimeError('locked')",
                      "if self.value is not None: raise OverflowError(n)"]
            rejected = submit(reversed(guards))
            assert rejected["status"] == "REJECTED", rejected
            assert any("test_path_" in key for key in rejected["evaluation"]["regressed"]), rejected
            assert path.read_bytes() == original
            assert submit(guards)["staged"]
            assert path.read_bytes() == original.replace(b"ValueError", b"OverflowError")
    print("PASS staged interaction regression, untouched input and verified correction")


if __name__ == "__main__":
    check_read_cost(Path(sys.argv[1]).resolve())
    check_interactions(Path(sys.argv[1]).resolve())
    check_staging(Path(sys.argv[1]).resolve())
    check_graph(Path(sys.argv[1]).resolve())
    check_lines(Path(sys.argv[1]).resolve())
    check(Path(sys.argv[1]).resolve())
