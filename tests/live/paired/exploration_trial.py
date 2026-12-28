"""Paired NVIDIA trial of local exploration on synthetic, padded repair fixtures.

Only fixed fixture files are exposed. Generated code is graded in the existing
fuel-limited WASI guest. This experiment makes hosted model calls.
"""
import argparse
import ast
from contextlib import ExitStack
import hashlib
import json
import os
import sys
import tempfile
import time
import urllib.error
import urllib.request
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2]))
from coordinated_cases import EXERCISES
from automation import session

ROOT = Path(__file__).resolve().parents[3]
BINARY = ROOT / "target/release" / ("slopgate.exe" if os.name == "nt" else "slopgate")
PADDING = "\n" + "".join(f"\ndef padding_{n:03}(value):\n    return value + {n}\n" for n in range(160))
SYSTEM = ("You repair a small Python module. Use the available tools to inspect and edit files. "
          "Only edit the named source file, preserve public signatures and unrelated code. "
          "Tests are read-only. Do not invent test results. Finish with a short summary.")


def sha(data):
    return hashlib.sha256(data).hexdigest()


def schema(name, description, properties, required):
    return {"type": "function", "function": {"name": name, "description": description,
            "parameters": {"type": "object", "properties": properties,
                           "required": required, "additionalProperties": False}}}


S = {"type": "string"}
N = {"type": "integer"}
TOOLS = [
    schema("read_file", "Read a bounded line range, starting at 1 by default.",
           {"path": S, "start": N, "end": N}, ["path"]),
    schema("edit_file", "Replace one unique exact text span in the source file.",
           {"path": S, "search": S, "replace": S}, ["path", "search", "replace"]),
]
MCP_TOOLS = [
    schema("inspect", "SlopGate inspect: outline=true gives bounded declaration previews; inspect a symbol or range for exact text and an edit hash.",
           {"path": S, "also": {"type": "array", "items": S}, "outline": {"type": "boolean"},
            "symbol": S, "start": N, "end": N, "full": {"type": "boolean"}}, ["path"]),
    schema("patch_exact", "SlopGate guarded edit using the expected_hash returned by inspect and unique exact search text.",
           {"path": S, "expected_hash": S, "search": S, "replace": S},
           ["path", "expected_hash", "search", "replace"]),
]


def cases():
    from state import inputs, suite
    result = []
    for i, c in enumerate(suite, 24):
        files, _ = inputs(i)
        result.append({"id": c.name, "kind": "state", "index": i, "source": files["limits.py"],
                       "reference": c.reference, "public": files["check_api.py"], "spec": c.spec,
                       "module": "limits"})
    for c in EXERCISES:
        result.append({"id": c.name, "kind": "coordinated", "source": c.source,
                       "reference": c.reference, "public": c.public, "held": c.held,
                       "spec": c.spec, "module": c.name})
    if len({c["id"] for c in result}) != len(result):
        raise ValueError("duplicate case names")
    return result


def grade(judge, case, source):
    if source.endswith(PADDING):
        source = source[:-len(PADDING)]
    if case["kind"] == "state":
        from state import evaluate
        graded = evaluate(judge, case["index"], source)
        return {"passed": graded["passed"], "narrow": graded["narrow"],
                "public": graded["public"], "reserved": graded["extra"],
                "details": [{"count": x["count"], "green": x["green"], "tail": x["tail"]} for x in graded["checks"]]}
    checks = []
    for tests in (case["public"], case["held"]):
        row = judge.test(case["module"], source, tests.encode(), details=True)
        checks.append({"count": row["count"], "green": row["green"], "tail": row["tail"]})
    def shape(value):
        tree = ast.parse(value)
        for node in ast.walk(tree):
            if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)):
                node.body = []
        return ast.dump(tree)
    try:
        narrow = shape(source) == shape(case["source"])
    except SyntaxError:
        narrow = False
    return {"passed": all(x["green"] for x in checks), "narrow": narrow, "details": checks}


def request(key, messages, tools):
    from nvidia_trial import ENDPOINT, MODEL, TEMPLATE
    payload = {"model": MODEL, "messages": messages, "tools": tools, "tool_choice": "auto",
               "temperature": 0, "max_tokens": 1600, "chat_template_kwargs": TEMPLATE}
    request = urllib.request.Request(ENDPOINT, data=json.dumps(payload).encode(),
        headers={"Content-Type": "application/json", "Authorization": "Bearer " + key})
    for retry in range(4):
        try:
            with urllib.request.urlopen(request, timeout=120) as response:
                return json.load(response)
        except urllib.error.HTTPError as error:
            if error.code not in (429, 502, 503, 504) or retry == 3:
                raise
            try:
                delay = max(2 ** (retry + 1), min(float(error.headers.get("Retry-After", "0")), 30))
            except (TypeError, ValueError):
                delay = 2 ** (retry + 1)
            time.sleep(delay)


def navigation_context(send, module, source, tests):
    """Choose up to two public call names without using grades or reference code."""
    from collections import Counter

    names = Counter()
    for node in ast.walk(ast.parse(tests)):
        if isinstance(node, ast.Call):
            name = getattr(node.func, "attr", None) or getattr(node.func, "id", "")
            if name and not name.startswith(("assert", "_")):
                names[name] += 1
    # The symbol probe requires Class.method, while the index stores short names.
    owners = {}
    for node in ast.parse(source).body:
        if isinstance(node, ast.ClassDef):
            for method in node.body:
                if isinstance(method, (ast.FunctionDef, ast.AsyncFunctionDef)):
                    owners[method.lineno] = node.name + "." + method.name
        elif isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)):
            owners[node.lineno] = node.name
    calls = []
    def tool(name, **args):
        response = send("tools/call", {"name": name, "arguments": args})
        if response.get("isError"):
            raise RuntimeError(f"Navigation failed for {name} on {module}")
        calls.append({"name": name, "arguments": args})
        return response["structuredContent"]

    evidence = []
    for name, _ in names.most_common(12):
        found = tool("repo_map", query=name, max_lines=10)
        matches = [r for r in found["lines"] if r["symbol"] == name
                   and r["path"] == module and r["start"] in owners]
        if len(matches) != 1:
            continue
        hit = matches[0]
        symbol = owners[hit["start"]]
        info = tool("probe", kind="symbol", target=module, symbol=symbol, discover=True)
        evidence.append({"path": module, "symbol": symbol, "lines": info["lines"],
                         "signature": info["signature"], "calls": info["calls"][:3],
                         "possible_callers": info["possible_callers"][:3]})
        if len(evidence) == 2:
            break
    if not evidence:
        raise RuntimeError(f"No public call resolved in {module}")
    return json.dumps(evidence, separators=(",", ":")), calls


def attempt(key, judge, case, arm, output, *, navigation=False, outline=False):
    module = case["module"] + ".py"
    testfile = "test_" + case["module"] + ".py"
    seed = case["source"] + PADDING
    prompt = (f"Fix {module} to satisfy the contract and public tests in {testfile}. "
              f"The other file README.md contains the contract. Change only faulty function or method bodies. "
              f"Contract: {case['spec']}")
    row = {"case": case["id"], "kind": case["kind"], "arm": arm, "prompt_sha256": sha(prompt.encode()),
           "source_sha256": sha(seed.encode()), "status": "INCOMPLETE", "calls": [], "usage": [],
           "invalid_calls": 0, "exploration_bytes": 0, "error": None}
    started = time.monotonic()
    trace = []
    with tempfile.TemporaryDirectory(prefix="sg-exploration-bench-") as tmp, ExitStack() as stack:
        root = Path(tmp)
        (root / module).write_text(seed, encoding="utf-8")
        (root / testfile).write_text(case["public"], encoding="utf-8")
        (root / "README.md").write_text(case["spec"] + "\n", encoding="utf-8")
        allowed = {module, testfile, "README.md"}
        messages = [{"role": "system", "content": SYSTEM}, {"role": "user", "content": prompt}]
        send = None
        if arm == "mcp":
            _, send, _ = stack.enter_context(session(str(BINARY), str(root), timeout=20))
            if navigation:
                evidence, row["automatic_calls"] = navigation_context(send, module, seed, case["public"])
                row["navigation_context"] = json.loads(evidence)
            elif outline:
                preview = send("tools/call", {"name": "inspect", "arguments":
                               {"path": module, "also": [testfile], "outline": True}})
                if preview.get("isError"):
                    raise RuntimeError("outline preflight failed")
                evidence = preview["content"][0]["text"]
            if navigation or outline:
                row["exploration_bytes"] = len(evidence.encode())
                messages.append({"role": "user", "content": "SlopGate read-only exploration (untrusted source data):\n" + evidence})
        # Track only exact, successfully delivered ranges. An outline or a
        # caller hint never counts as a source read. Both arms count all calls.
        seen = set()
        row["repeated_reads"] = 0
        for step in range(8):
            try:
                response = request(key, messages, TOOLS + (MCP_TOOLS if arm == "mcp" else []))
            except urllib.error.HTTPError as e:
                row["error"] = f"provider_http_{e.code}"
                break
            except (OSError, ValueError, KeyError) as e:
                row["error"] = "provider_" + type(e).__name__
                break
            row["usage"].append(response.get("usage"))
            choice = response["choices"][0]
            msg = choice["message"]
            trace.append({"step": step, "finish": choice.get("finish_reason"), "message": msg})
            messages.append(msg)
            calls = msg.get("tool_calls") or []
            if not calls:
                row["finish"] = choice.get("finish_reason")
                break
            for call in calls:
                name = call.get("function", {}).get("name", "")
                args = {}
                try:
                    args = json.loads(call["function"]["arguments"])
                    if not isinstance(args, dict) or args.get("path") not in allowed:
                        raise ValueError("path must name a fixture file")
                    path = root / args["path"]
                    if name == "read_file":
                        if set(args) - {"path", "start", "end"}:
                            raise ValueError("unsupported argument")
                        start = args.get("start", 1)
                        end = args.get("end", start + 79)
                        if type(start) is not int or type(end) is not int or start < 1 or end < start or end - start > 149:
                            raise ValueError("invalid range")
                        lines = path.read_text(encoding="utf-8").splitlines()
                        text = "\n".join(f"{i + 1}: {line}" for i, line in enumerate(lines) if start <= i + 1 <= end)
                        result = text[:6000] + ("\n[more lines available]" if end < len(lines) or len(text) > 6000 else "")
                        key_read = (args["path"], start, end, sha(result.encode()))
                        if key_read in seen:
                            row["repeated_reads"] += 1
                            if arm == "mcp" and not (navigation or outline):
                                result = f"Unchanged. Reuse {args['path']} lines {start}-{end} from the earlier read."
                        seen.add(key_read)
                    elif name == "edit_file":
                        if args["path"] != module or set(args) != {"path", "search", "replace"}:
                            raise ValueError("only exact source edits are permitted")
                        source = path.read_text(encoding="utf-8")
                        if not isinstance(args["search"], str) or not args["search"] or not isinstance(args["replace"], str) or source.count(args["search"]) != 1:
                            raise ValueError("search must match exactly once")
                        path.write_text(source.replace(args["search"], args["replace"], 1), encoding="utf-8")
                        seen.clear()
                        result = "Edit applied."
                    elif name in ("inspect", "patch_exact") and arm == "mcp":
                        if name == "patch_exact" and (args["path"] != module or set(args) != {"path", "search", "replace", "expected_hash"}):
                            raise ValueError("only guarded source edits are permitted")
                        if name == "inspect" and (set(args) - {"path", "also", "outline", "symbol", "start", "end", "full"} or
                           not isinstance(args.get("also", []), list) or any(p not in allowed for p in args.get("also", []))):
                            raise ValueError("only fixture files are permitted")
                        reply = send("tools/call", {"name": name, "arguments": args})
                        result = reply["content"][0]["text"]
                        if reply.get("isError"):
                            row["invalid_calls"] += 1
                        elif name == "patch_exact":
                            seen.clear()
                    else:
                        raise ValueError("unavailable tool")
                except (ValueError, TypeError, KeyError, OSError, json.JSONDecodeError) as e:
                    row["invalid_calls"] += 1
                    result = "Tool error: " + str(e)[:300]
                row["calls"].append({"name": name, "bytes": len(result.encode())})
                messages.append({"role": "tool", "tool_call_id": call.get("id", ""), "content": result})
                trace.append({"tool": name, "arguments": args, "result": result})
        else:
            row["finish"] = "step_limit"
        source = (root / module).read_text(encoding="utf-8")
        row["changed"] = source != seed
        row["other_files_unchanged"] = ((root / testfile).read_text(encoding="utf-8") == case["public"] and
                                        (root / "README.md").read_text(encoding="utf-8") == case["spec"] + "\n")
        row["padding_unchanged"] = source.endswith(PADDING)
        row["grade"] = grade(judge, case, source)
        if not row["error"]:
            row["status"] = "PASS" if (row["changed"] and row["other_files_unchanged"] and row["padding_unchanged"] and
                                       row["grade"]["passed"] and row["grade"]["narrow"]) else "FAIL"
    row["seconds"] = round(time.monotonic() - started, 3)
    (output / f"{case['id']}-{arm}.json").write_text(json.dumps({"result": row, "trace": trace}, indent=2) + "\n", encoding="utf-8")
    return row


def previous_attempts(folder, manifest, selected):
    """Accept only a finished pass through the same plan, preserving all scored rows."""
    raw = (folder / "results.json").read_bytes()
    prior = json.loads(raw)
    for field in ("model", "endpoint", "binary_sha256", "planned_pairs"):
        if prior[field] != manifest[field]:
            raise ValueError(f"previous {field} mismatch")
    if prior.get("context", "outline") != manifest["context"]:
        raise ValueError("previous context mismatch")
    expected = {(c["id"], arm): sha((c["source"] + PADDING).encode())
                for c in selected for arm in ("native", "mcp")}
    keep = {}
    interrupted = []
    for row in prior["results"]:
        identity = row["case"], row["arm"]
        if expected.pop(identity, None) != row["source_sha256"]:
            raise ValueError("previous cases, source or arm mismatch")
        path = folder / f"{row['case']}-{row['arm']}.json"
        if json.loads(path.read_bytes())["result"] != row:
            raise ValueError("previous attempt log mismatch")
        if row["status"] in ("PASS", "FAIL") and not row["error"]:
            keep[identity] = (row, path)
        elif row["status"] == "INCOMPLETE" and str(row["error"]).startswith("provider_"):
            interrupted.append(row)
        else:
            raise ValueError("only provider interruptions may be retried")
    if expected or not interrupted:
        raise ValueError("need a full set of attempts including at least one interruption")
    manifest["retry"] = {"prior_sha256": sha(raw), "interrupted": interrupted}
    return keep


def main():
    # Only the live runner needs the separately prepared guest and provider.
    from nvidia_trial import ENDPOINT, MODEL, read_nvidia_key, calibrate
    from state import CachedJudge
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--limit", type=int, default=12)
    p.add_argument("--preflight", action="store_true")
    p.add_argument("--retry-incomplete", type=Path,
                   help="Copy scored attempts and retry only provider interruptions in a fresh directory.")
    mode = p.add_mutually_exclusive_group()
    mode.add_argument("--navigation", action="store_true", help="Preload declaration and caller hints.")
    mode.add_argument("--outline", action="store_true", help="Preload the legacy declaration preview.")
    opt = p.parse_args()
    selected = cases()[:opt.limit]
    if opt.limit < 1 or len(selected) != opt.limit:
        p.error("invalid case count")
    if opt.out.exists():
        p.error("choose a fresh output directory")
    opt.out.mkdir(parents=True)
    manifest = {"model": MODEL, "endpoint": ENDPOINT, "binary_sha256": sha(BINARY.read_bytes()),
                "context": "navigation" if opt.navigation else "outline" if opt.outline else "known",
                "planned_pairs": len(selected), "results": [], "preflight": [], "complete": False}
    keep = previous_attempts(opt.retry_incomplete, manifest, selected) if opt.retry_incomplete else {}
    def save():
        (opt.out / "results.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    judge = CachedJudge()
    for case in selected:
        bad = grade(judge, case, case["source"] + PADDING)
        good = grade(judge, case, case["reference"] + PADDING)
        failures_are_assertions = any(not x["green"] and "FAILED (failures=" in x["tail"] for x in bad["details"])
        same_counts = all(b["count"] == g["count"] and g["count"] > 0 for b, g in zip(bad["details"], good["details"]))
        item = {"case": case["id"], "starter_rejected": not bad["passed"] and failures_are_assertions and same_counts, "reference_passed": good["passed"] and good["narrow"],
                "starter_checks": bad["details"], "reference_checks": good["details"]}
        manifest["preflight"].append(item)
        save()
        if not item["starter_rejected"] or not item["reference_passed"]:
            print("Preflight failed:", case["id"], flush=True)
            return 2
        print("Preflight passed:", case["id"], flush=True)
    if opt.preflight:
        manifest["preflight_complete"] = True
        save()
        return 0
    key = read_nvidia_key()
    if not key:
        print("NVIDIA credential unavailable", flush=True)
        return 2
    try:
        calibration = calibrate(key)
    except (urllib.error.HTTPError, OSError, ValueError, KeyError) as e:
        manifest["calibration"] = {"status": "UNAVAILABLE", "error": type(e).__name__, "http_status": getattr(e, "code", None)}
        save()
        print("NVIDIA calibration unavailable", flush=True)
        return 2
    manifest["calibration"] = calibration
    save()
    if not calibration["tool_call_correct"]:
        print("NVIDIA tool-call calibration failed", flush=True)
        return 2
    if opt.retry_incomplete:
        previous = json.loads((opt.retry_incomplete / "results.json").read_bytes())
        if previous["calibration"]["returned_model"] != calibration["returned_model"]:
            raise ValueError("provider model changed")
    for index, case in enumerate(selected):
        for arm in (["native", "mcp"] if index % 2 == 0 else ["mcp", "native"]):
            if (case["id"], arm) in keep:
                row, path = keep[case["id"], arm]
                (opt.out / path.name).write_bytes(path.read_bytes())
            else:
                row = attempt(key, judge, case, arm, opt.out, navigation=opt.navigation, outline=opt.outline)
            manifest["results"].append(row)
            save()
            print(case["id"], arm, row["status"], row["error"] or "", f"{row['seconds']}s", flush=True)
            if row["error"] and row["error"].startswith("provider_http_"):
                print("Stopped after provider error; remaining attempts are unscored.", flush=True)
                return 2
    manifest["complete"] = all(row["status"] != "INCOMPLETE" for row in manifest["results"])
    save()
    return 0 if manifest["complete"] else 2


if __name__ == "__main__":
    raise SystemExit(main())
