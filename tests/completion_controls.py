"""A failed suite or a vacuous regression must never grant a completion receipt."""
import argparse
import hashlib
import json
import subprocess
import tempfile
from pathlib import Path

from automation import CASES, check, session, write


def run(binary, case, mode, root):
    lang, cmd, src, test, before, body, extra = case
    write(root, {src: before, **extra})
    if lang == "cargo":
        subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=root, check=True)
    with session(binary, root) as (call, send, _):
        argv = cmd.split()
        call("begin_task", title="Price must equal two", strict_repair=True,
             scope=[src, test], required_suites=[argv])
        if mode == "vacuous":
            body = (body.replace("== 2", "> 0").replace("!= 2", "< 0")
                    .replace("price(), 2", "price(), price()").replace("price(), 2)", "price(), price())"))
        elif mode == "broken":
            body = body.replace("price", "absent").replace("Price.", "Absent.").replace("Price()", "Absent()")
        write(root, {test: body, src: before.replace("1", "2") if mode != "unchanged" else before})
        row = call("run_smart", argv=argv, verify=True, finish=True, full=True, timeout_ms=90000)
        check(row["status"] in ("FAIL", "UNVERIFIED") and not row.get("finish"), row)
        check((row["exit"] == 0) == (mode == "vacuous") and not row["timed_out"], row)
        if mode == "vacuous":
            check(row["test_passed"] == 1 and row["reproductions"] == 0, row)
        if mode == "unchanged":
            check(row["test_failed"] > 0, row)
        direct = send("tools/call", {"name": "finish_task", "arguments": {}})
        check(direct.get("isError") or direct["structuredContent"]["status"] != "PASS", direct)
        check(not (root / ".slopgate/acceptance.json").exists(), "false receipt")
        return dict(language=lang, mode=mode, status=row["status"], exit=row["exit"], accepted=False)


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("--binary", type=Path, required=True)
    p.add_argument("--out", type=Path, required=True)
    args = p.parse_args()
    python = ("python", "python -m unittest discover -s tests", "price.py", "tests/test_price.py",
              "def price(): return 1\n", "import unittest\nfrom price import price\nclass Test(unittest.TestCase):\n    def test_price(self): self.assertEqual(price(), 2)\n", {})
    rows = []
    for case in [python, *CASES]:
        for mode in ("broken", "unchanged", "vacuous"):
            with tempfile.TemporaryDirectory() as folder:
                rows.append(run(args.binary.resolve(), case, mode, Path(folder)))
                print(rows[-1], flush=True)
    args.out.write_text(json.dumps(dict(binary_sha256=hashlib.sha256(args.binary.read_bytes()).hexdigest(),
                                       rows=rows), indent=2) + "\n", encoding="utf8")
