"""Live Node controls. Never credit crashes, skips, changed identities or unstable failures."""

import argparse
import hashlib
import json
import tempfile
from pathlib import Path

from automation import check, session, write

SOURCE = "module.exports=1;\n"
TARGET = "price.test.js"
ARGS = ["node", "--test", "--test-reporter=tap", TARGET]
SETUP = """const test=require('node:test');
const assert=require('node:assert/strict');
const value=require('./price');
"""


def evaluate(binary, folder, name, body):
    root = folder / "work"
    root.mkdir()
    write(root, {"price.js": SOURCE})
    with session(binary, root) as (call, _, __):
        call(
            "begin_task",
            title="check price",
            requirements=["price equals two"],
            scope=["price.js", TARGET],
            acceptance=["price returns two"],
            required_suites=[ARGS],
            strict_repair=True,
        )
        write(root, {TARGET: SETUP + body, "price.js": "module.exports=2;\n"})
        result = call("run_smart", argv=ARGS, full=True)
        check(
            result.get("status") == "UNVERIFIED"
            and result["exit"] == 0
            and result["test_passed"] > 0
            and result["reproductions"] == 0,
            result,
        )
        if name in {"changed_ids", "unstable"}:
            check("Unstable replay" in result["reason"], result)
        else:
            check("Expected matching test identities" in result["reason"], result)
        if name == "unstable":
            check(
                (folder / "attempt").read_text() == "2",
                "both baseline runs are required",
            )
        if name == "skip":
            check(result["test_skipped"] == 1, result)
        check(not (root / ".slopgate/acceptance.json").exists(), "incorrect acceptance")
        return result["status"]


def cases(folder):
    return {
        "skip": "test.skip('price',()=>assert.equal(value,2)); test('positive',()=>assert.ok(value>0));",
        "crash": "test('price',()=>{if(value===1) throw new TypeError('setup'); assert.equal(value,2)});",
        "changed_ids": "test('price-'+value,()=>assert.equal(value,2));",
        "unstable": """const fs=require('node:fs');
const file="""
        + json.dumps(str(folder / "attempt"))
        + """;
let attempt=0;
if(value===1) {
    attempt=fs.existsSync(file)?2:1;
    fs.writeFileSync(file,String(attempt));
}
test('first',()=>assert.notEqual(attempt,1));
test('second',()=>assert.notEqual(attempt,2));
""",
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    results = {}
    for name in cases(Path(".")):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            results[name] = evaluate(
                args.binary.resolve(), folder, name, cases(folder)[name]
            )
    report = {
        "binary_sha256": hashlib.sha256(args.binary.read_bytes()).hexdigest(),
        "rejected": results,
    }
    with args.out.open("x") as out:
        json.dump(report, out, indent=2)
    print(results)
