"""Summarize a saved exploration trial without running candidates or models."""
import argparse
from collections import Counter
import json
import statistics
from pathlib import Path


def reason(row):
    if row["status"] == "PASS":
        return "Pass"
    if row.get("error"):
        return "Incomplete: " + row["error"]
    reasons = []
    if not row.get("changed"):
        reasons.append("unchanged")
    if not row.get("padding_unchanged"):
        reasons.append("unrelated padding changed")
    if not row.get("other_files_unchanged"):
        reasons.append("non-source file changed")
    grade = row.get("grade", {})
    if not grade.get("narrow"):
        reasons.append("structural change")
    for label, check in zip(("public", "reserved"), grade.get("details", [])):
        if not check.get("green"):
            lines = check.get("tail", "").splitlines()
            clue = next((line for line in reversed(lines) if line.startswith(("AssertionError:", "KeyError:", "TypeError:", "ValueError:", "ERROR:", "FAIL:"))), "failed")
            reasons.append(label + ": " + clue[:160])
    return "; ".join(reasons) or "Failed acceptance checks"


def total(row, key):
    uses = row.get("usage", [])
    if not uses or any(not isinstance(v, dict) or not isinstance(v.get(key), int) for v in uses):
        return None
    return sum(v[key] for v in uses)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("results", type=Path)
    p.add_argument("--out", type=Path, required=True)
    opt = p.parse_args()
    data = json.loads(opt.results.read_text(encoding="utf-8"))
    rows = data["results"]
    pairs = {}
    for row in rows:
        group = pairs.setdefault(row["case"], {})
        if row["arm"] in group:
            raise ValueError("duplicate attempt")
        group[row["arm"]] = row
    for name, group in pairs.items():
        if len(group) == 2 and (group["native"]["prompt_sha256"] != group["mcp"]["prompt_sha256"] or
                                group["native"]["source_sha256"] != group["mcp"]["source_sha256"]):
            raise ValueError("pair mismatch: " + name)
    context = data.get("context", "outline")
    if context not in {"known", "outline", "navigation"}:
        raise ValueError("Unknown exploration context")
    treatment = ("The harness used repo_map and symbol probes with discovery on up to two names from public calls. "
                 "It supplied declaration ranges, signatures and possible callers to the MCP arm."
                 if context == "navigation" else
                 "The harness supplied a multi-file declaration outline to the MCP arm."
                 if context == "outline" else
                 "The named files needed no automatic context. Identical native read results were compacted in the MCP arm.")
    lines = [f"# NVIDIA NIM {context} comparison", "", f"Model requested: `{data['model']}`.",
             f"Server-reported model: `{data.get('calibration', {}).get('returned_model')}`.",
             f"SlopGate executable SHA-256: `{data['binary_sha256']}`.",
             f"Planned pairs: {data['planned_pairs']}; completed arm attempts: {len(rows)}; run complete: {data['complete']}.", "",
             "Both arms received the same task, padded source and bounded native read and edit tools. "
             + treatment + " The MCP arm could also call inspect and patch_exact. "
             "Public and reserved tests ran afterward in WASI. The comparison covers the entire workflow, including the tool menu.", "",
             "| Case | Native | MCP |", "| --- | --- | --- |"]
    for name, group in pairs.items():
        cell = lambda arm: reason(group[arm]).replace("|", "\\|") if arm in group else "Not run"
        lines.append(f"| {name} | {cell('native')} | {cell('mcp')} |")
    lines.extend(["", "| Arm | PASS / attempts | Incomplete | Median seconds | Prompt tokens | Completion tokens | Missing usage |",
                  "| --- | --- | --- | --- | --- | --- | --- |"])
    for arm in ("native", "mcp"):
        group = [r for r in rows if r["arm"] == arm]
        prompts = [total(r, "prompt_tokens") for r in group]
        completions = [total(r, "completion_tokens") for r in group]
        missing = sum(a is None or b is None for a, b in zip(prompts, completions))
        med = round(statistics.median(r["seconds"] for r in group), 2) if group else "n/a"
        lines.append(f"| {arm} | {sum(r['status']=='PASS' for r in group)} / {len(group)} | {sum(r['status']=='INCOMPLETE' for r in group)} | {med} | {sum(x for x in prompts if x is not None)} | {sum(x for x in completions if x is not None)} | {missing} |")
    for arm in ("native", "mcp"):
        counts = Counter(call["name"] for r in rows if r["arm"] == arm for call in r["calls"])
        lines.append(f"\n{arm} model-selected tool calls: `{dict(counts)}`.")
        attempts = [r for r in rows if r["arm"] == arm]
        if attempts and all("repeated_reads" in r for r in attempts):
            repeats = sum(r["repeated_reads"] for r in attempts)
            lines.append(f"The {arm} arm requested {repeats} unchanged ranges again.")
    if context == "navigation":
        automatic = Counter(
            call["name"] for r in rows for call in r.get("automatic_calls", []))
        lines.append(f"\nAutomatic navigation calls from the harness: `{dict(automatic)}`.")
    matched = [g for g in pairs.values() if set(g) == {"native", "mcp"} and
               all(g[a]["status"] in ("PASS", "FAIL") for a in ("native", "mcp"))]
    outcomes = Counter((g["native"]["status"], g["mcp"]["status"]) for g in matched)
    lines.append(f"\nMatched pairs: both pass {outcomes[('PASS', 'PASS')]}, both fail {outcomes[('FAIL', 'FAIL')]}, "
                 f"native only {outcomes[('PASS', 'FAIL')]}, MCP only {outcomes[('FAIL', 'PASS')]}.")
    for arm in ("native", "mcp"):
        group = [r for r in rows if r["arm"] == arm]
        shown = sum(r.get("exploration_bytes", 0) + sum(c["bytes"] for c in r["calls"]) for r in group)
        lines.append(f"\n{arm} delivered tool/evidence text: {shown} bytes across {len(group)} attempts (not a token count).")
    limited = [f"{r['case']} ({r['arm']}, {r['status']})" for r in rows if r.get("finish") == "step_limit"]
    if limited:
        lines.append("\nReached the eight-request limit: " + ", ".join(limited) +
                     ". The final saved candidate was still graded; a PASS does not imply the model finished its turn.")
    lines.extend(["", "The fixtures are synthetic, previously used Python repairs with artificial padding; this is not a held-out production benchmark. One attempt per arm does not measure model variance. Token totals are provider-reported across requests, include repeated conversation history and are not a cost estimate. Failure details and individual traces are in the run directory.", ""])
    opt.out.write_text("\n".join(lines), encoding="utf-8")


if __name__ == "__main__":
    main()
