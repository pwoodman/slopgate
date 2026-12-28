"""Cross-check the local evidence bundle. A consistent bundle can include unverified platforms."""

import argparse
import hashlib
import json
import math
import statistics
from collections import Counter, defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
TICKETS = {"pagination", "billing", "webhooks", "cache"}
MODES = {"previous", "separate", "batched", "repair", "batched_text", "repair_text"}


def require(value, message):
    if not value:
        raise ValueError(message)


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def verify_controls(name, report, digest):
    require(report["repair_profile"] is (name == "profile"), "incorrect profile")
    tests = report["results"]
    require(
        len(tests) == 4 and {r["case"] for r in tests} == TICKETS,
        "incomplete " + name,
    )
    for r in tests:
        require(
            r["quality_pass"]
            and r["scope_pass"]
            and r["checks"]
            == {
                "public": "PASS",
                "hidden": "PASS",
                "candidate": "PASS",
                "reference": "PASS",
                "original": "FAIL",
            }
            and r["mutations"] == ["FAIL"] * (3 if r["case"] == "cache" else 2)
            and len(r["mutations"]) == r["total"]
            and r["status"] == "PASS"
            and r["killed"] == r["total"] > 0,
            "control failure " + r["case"],
        )
        if name == "controls":
            require(
                r["red"] == "FAIL"
                and r["green"] == "PASS"
                and r["binary_sha256"] == digest
                and r["bad_suites_rejected_by_grader"] == 5
                and set(r["gate_on_bad_tests"])
                == {"literal", "empty", "skipped", "always_failing", "disconnected"}
                and all(s == "FAIL" for s in r["gate_on_bad_tests"].values()),
                "weak regression accepted",
            )
        else:
            require(
                [call["tool"] for call in r["calls"]]
                == ["begin_task", "patch_exact", "patch_exact"],
                "wrong workflow",
            )
    require(sum(r["total"] for r in tests) == 9, "mutation set changed")


def evidence(folder, binary):
    digest = sha(binary)

    def load(name):
        report = json.loads((folder / (name + ".json")).read_text(encoding="utf-8-sig"))
        require(report["binary_sha256"] == digest, name + " binary mismatch")
        return report

    rust = json.loads((folder / "rust.json").read_bytes())
    final = rust["final_isolated"]
    require(
        not final["failed_tests"]
        and not final["missing_pid"]
        and sum(r["passed"] for r in final["groups"]) >= 108
        and all(r["failed"] == r["ignored"] == 0 for r in final["groups"]),
        "Rust suite incomplete",
    )
    for check_name in ("quick", "validation"):
        run = load(check_name)
        stages = ["self-test", "protocol"]
        if check_name == "validation":
            stages += ["install", "tree", "grader", "controls", "workflow", "profile"]
        require(
            run["complete"] is True
            and run["status"] == "PASS"
            and run["planned"] == stages == [r["name"] for r in run["results"]]
            and all(r["status"] == "PASS" and r["exit"] == 0 for r in run["results"]),
            "incomplete local validation",
        )
    native, services = load("native"), load("services")
    for field in ("fixture_sha256", "os", "architecture", "python", "release"):
        require(native[field] == services[field], "different worker inputs " + field)
    rows = defaultdict(list)
    for report in (native, services):
        require(
            report["complete"] and len(report["results"]) == report["planned"] > 0,
            "partial worker report",
        )
        keys = set()
        for row in report["results"]:
            key = (row["area"], row["name"])
            require(key not in keys, "duplicate row " + str(key))
            keys.add(key)
            require(
                row["status"] in {"PASS", "UNVERIFIED"}, "failed worker " + str(key)
            )
            rows[key].append(row)
    require(
        all(r["status"] == "PASS" for r in services["results"]),
        "service worker incomplete",
    )
    areas = Counter(area for area, _ in rows)
    require(
        areas["language"] == 30
        and areas["grammar"] == 40
        and areas["regex"] == 10
        and areas["sql"] == 10
        and areas["sql_syntax"] == 10,
        "missing test profiles",
    )
    require(
        all(("grammar", name) in rows for area, name in rows if area == "language"),
        "language without grammar",
    )
    resolved = {}
    for (area, name), attempts in rows.items():
        usable = [
            r
            for r in attempts
            if r["status"] == "PASS" and not (area == "sql" and r["worker"] != "native")
        ]
        resolved[area, name] = "PASS" if usable else "UNVERIFIED"
    totals = {
        area: dict(Counter(v for (key, n), v in resolved.items() if key == area))
        for area in sorted(areas)
    }
    for name in ("controls", "workflow", "profile"):
        report = load(name)
        verify_controls(name, report, digest)
    replay = load("replay")
    require(
        replay["mismatched"] == 0 and replay["matched"] == len(replay["results"]) > 0,
        "replay grader drift",
    )
    require(
        all(
            not r["differences"] and r["accepted"] == r["independently_valid"]
            for r in replay["results"]
        ),
        "gate disagrees with replay grader",
    )
    corpus = load("corpus")
    tickets = corpus["tickets"]
    require(
        len({t["id"] for t in tickets}) == len(tickets) == 300,
        "duplicate or missing ticket",
    )
    dev = {t["id"] for t in tickets if t["partition"] == "development"}
    checks = corpus["reference_edit_controls"]
    require(
        len(dev) == len(checks) == 216
        and all(t["partition"] in ("development", "holdout") for t in tickets)
        and dev == {t["id"] for t in checks},
        "unmatched or held-out control",
    )
    require(
        all(r["status"] in ("PASS", "UNVERIFIED") for r in checks),
        "source edit failure",
    )
    require(
        all(t["resolution"] == "UNVERIFIED" for t in tickets),
        "source controls cannot grade resolution",
    )
    require(
        not (
            {t["repo"] for t in tickets if t["id"] in dev}
            & {t["repo"] for t in tickets if t["id"] not in dev}
        ),
        "overlapping repositories",
    )
    parity = load("source-parity")
    comparisons = parity["results"]
    require(
        parity["complete"] is True
        and parity["planned"] == len(comparisons) == len(dev)
        and {r["id"] for r in comparisons} == dev,
        "missing source comparison",
    )
    originals = {r["id"]: r for r in checks}
    for row in comparisons:
        original = originals[row["id"]]
        if original["status"] != "PASS":
            require(
                row["status"] == "UNVERIFIED" and not row.get("git_parity"),
                "unsupported comparison",
            )
            continue
        require(
            row["git_parity"] is True
            and row["source_sha256"] == original["source_sha256"]
            and row["after_sha256"] != row["source_sha256"]
            and row["hunks"] > 0,
            "source mismatch",
        )
        syntax_ok = (
            row["original"]["status"] == row["edited"]["status"] == "PASS"
            and row["malformed"]["status"] == "FAIL"
            and row["malformed"]["first_line"] == 1
            and row["malformed"]["issues"] > 0
        )
        require(
            row["status"] == ("PASS" if syntax_ok else "UNVERIFIED"),
            "syntax comparison mismatch",
        )
    matched = [r for r in comparisons if r.get("git_parity")]
    historical = json.loads((folder / "source-before.json").read_bytes())
    require(
        historical["binary_sha256"] != digest
        and historical["fixture_sha256"] == parity["fixture_sha256"]
        and historical["corpus_sha256"] == parity["corpus_sha256"] == corpus["sha256"]
        and historical["complete"]
        and len(historical["results"]) == len(dev),
        "wrong source baseline",
    )
    earlier = {r["id"]: r for r in historical["results"]}
    require(
        set(earlier) == dev
        and all(
            earlier[r["id"]].get("after_sha256") == r["after_sha256"]
            and earlier[r["id"]]["source_sha256"] == r["source_sha256"]
            for r in matched
        ),
        "inconsistent parity comparison",
    )
    timed = load("tree")
    require(
        timed["planned"] == len(timed["results"]) == 3
        and all(
            r["status"] == "PASS"
            and r["observed_alive"] == r["observed_stopped"] == 2
            and r["duration_ms"] >= r["timeout_ms"] == 3000
            and r["isolation"] == "job_object"
            for r in timed["results"]
        ),
        "process timeout evidence",
    )
    require(
        load("negatives")["rejected"]
        == dict.fromkeys(("skip", "crash", "changed_ids", "unstable"), "UNVERIFIED"),
        "misleading replay credited",
    )
    diags = load("diagnostics")
    old, new = diags["previous"], diags["current"]
    require(
        old["sha256"]
        == "b7c2e9e39a339ce050b7722339eaa9dfec28ceee38fc50b695c922d9113da91b"
        and new["sha256"] == digest
        and old["errors"] == new["errors"] == 6
        and old["raw_bytes"] == new["raw_bytes"] > 0
        and new["groups"] == 2
        and 0 < new["rendered_bytes"] < old["rendered_bytes"],
        "inconsistent diagnostic groups",
    )
    events = load("events")
    require(
        events["previous_sha256"]
        == "b7c2e9e39a339ce050b7722339eaa9dfec28ceee38fc50b695c922d9113da91b"
        and [r["build"] for r in events["results"]]
        == ["previous", "binary", "binary", "previous"]
        and all(
            r["warm"]["runs"] == 30
            and 0 < r["warm"]["median_ms"] <= r["warm"]["p95_ms"]
            and len(r["after_change_ms"]) == 6
            and min(r["after_change_ms"]) > 0
            for r in events["results"]
        ),
        "incomplete event parity",
    )
    compiler = load("compilers")["exit"]
    require(
        compiler["cpp"] == compiler["relaxed"] == 0
        and all(compiler[k] > 0 for k in ("macro_control", "c_control", "strict")),
        "compiler controls incomplete",
    )
    automation = load("automation")
    require(
        automation["checks"]
        == dict.fromkeys(("projects", "node", "cargo", "java", "go"), "PASS"),
        "native replay incomplete",
    )
    fresh = load("fresh")
    require(
        fresh["fresh"]
        and fresh["automatic"]
        and fresh["planned_arms"] == ["control"]
        and len(fresh["results"]) == 2
        and {r["case"] for r in fresh["results"]} == {"retry_after", "signed_query"}
        and all(
            r["arm"] == "control"
            and r["status"] == "PASS"
            and r["quality_pass"]
            and r["scope_pass"]
            and r["checks"]["original"] == "FAIL"
            and r["mutations"] == ["FAIL", "FAIL"]
            and r["bad_suites_rejected_by_grader"] == 5
            and list(r["gate_on_bad_tests"].values()) == ["FAIL"] * 5
            for r in fresh["results"]
        ),
        "untuned controls incomplete",
    )
    auto = load("automatic")
    require(
        auto["reference_assisted"] is True
        and auto["model_calls"] == 0
        and len(auto["profiles"]) == 9
        and all(r["status"] == "PASS" for r in auto["profiles"])
        and [(r["tools"], r["structured"]) for r in auto["profiles"]]
        == [
            (10, False),
            (10, False),
            (10, True),
            (10, True),
            (10, True),
            (20, True),
            (20, True),
            (20, True),
            (6, False),
        ],
        "automatic client profiles",
    )
    require(
        len(auto["repairs"]) == 4
        and {r["case"] for r in auto["repairs"]} == TICKETS
        and all(
            r["status"] == "PASS"
            and r["tool_calls"] == 3
            and r["mutants_killed"] == (3 if r["case"] == "cache" else 2)
            for r in auto["repairs"]
        ),
        "automatic client repair",
    )
    clients = load("client")
    require(
        clients["reference_assisted"] and clients["model_calls"] == 0,
        "incorrect measurement label",
    )
    small = json.loads((folder / "small-calls.json").read_bytes())
    require(
        [r["binary_sha256"] for r in small] == [clients["previous_sha256"], digest]
        and clients["previous_sha256"] != digest,
        "invalid comparison baseline",
    )
    navigation = load("navigation")
    nav = navigation["results"]
    require(
        navigation["previous_sha256"] == clients["previous_sha256"]
        and navigation["files"] == 1000
        and [r["build"] for r in nav] == ["previous", "current", "current", "previous"],
        "navigation comparison incomplete",
    )
    for r in nav:
        ok = r["imports"] == {"relative": True, "absolute": True} and not r["stale"]
        require(
            (ok or r["build"] == "previous")
            and r["impact_status"] == ("PASS" if ok else "FAIL")
            and r["range_status"] == "PASS"
            and len(r["range_ms"]) == 30
            and all(math.isfinite(t) and t > 0 for t in r["range_ms"]),
            "navigation result inconsistent",
        )
    for k in ("previous", "current"):
        times = sorted(t for r in nav if r["build"] == k for t in r["range_ms"])
        require(
            navigation["ranges"][k]
            == dict(
                runs=len(times),
                median_ms=round(statistics.median(times), 3),
                p95_ms=round(times[math.ceil(0.95 * len(times)) - 1], 3),
                max_ms=round(max(times), 3),
            ),
            "incorrect navigation timing",
        )
    samples = clients["results"]
    rounds = {r["iteration"] for r in samples}
    require(
        rounds == {0, 1, 2}
        and len(samples)
        == clients["planned"]
        == len(rounds) * len(TICKETS) * len(MODES)
        > 0,
        "partial cost report",
    )
    require(
        {(r["case"], r["mode"], r["iteration"]) for r in samples}
        == {(c, m, i) for c in TICKETS for m in MODES for i in rounds},
        "unpaired measurements",
    )
    costs = {}
    for mode in sorted(MODES):
        runs = [r for r in samples if r["mode"] == mode]
        for run in runs:
            require(
                run["status"] == "PASS"
                and run["mutants_killed"] == (3 if run["case"] == "cache" else 2)
                and math.isfinite(run["seconds"])
                and run["seconds"] > 0
                and run["strict_reproductions"]
                == (2 if mode.startswith("repair") else 0),
                "failed cost control",
            )
            calls = run["calls"]
            require(
                [c["name"] for c in calls]
                == (
                    [
                        "tools/list",
                        "begin_task",
                        "inspect",
                        "patch_exact",
                        "run_smart",
                        "patch_exact",
                        "run_smart",
                        "finish_task",
                    ]
                    if mode in {"previous", "separate"}
                    else ["tools/list", "begin_task", "patch_exact", "patch_exact"]
                )
                and all(
                    c["sent"] > 0 and c["received"] >= c["text"] >= 0 for c in calls
                )
                and run["request_bytes"] == sum(c["sent"] for c in calls[1:])
                and run["discovery_response"] == calls[0]["received"] > 0
                and run["tool_calls"] == len(calls) - 1
                and run["tool_text"] == sum(c["text"] for c in calls)
                and run["tool_response"] == sum(c["received"] for c in calls[1:]),
                "call accounting",
            )
        costs[mode] = {
            k: round(sum(r[k] for r in runs), 4)
            for k in (
                "seconds",
                "discovery_response",
                "tool_calls",
                "tool_text",
                "tool_response",
                "request_bytes",
            )
        }
    field_trial = load("token-fields")
    field_rows = field_trial["results"]
    require(
        field_trial["reference_assisted"] is True
        and field_trial["model_calls"] == 0
        and field_trial["previous_sha256"] == clients["previous_sha256"]
        and field_trial["tokenizer"].startswith("tiktoken ")
        and len(field_rows) == field_trial["planned"] == len(MODES) * len(TICKETS)
        and {(r["mode"], r["case"]) for r in field_rows}
        == {(m, c) for m in MODES for c in TICKETS},
        "incomplete token comparison",
    )
    fields = {}
    for row in field_rows:
        mode = row["mode"]
        require(
            row["status"] == "PASS"
            and row["iteration"] == 0
            and row["mutants_killed"] == (3 if row["case"] == "cache" else 2)
            and row["strict_reproductions"] == (2 if mode.startswith("repair") else 0)
            and set(row["tokens"]) == {"cl100k_base", "o200k_base"},
            "invalid token trial",
        )
        for encoding, values in row["tokens"].items():
            require(
                set(values) == {"definitions", "arguments", "rendered", "structured"}
                and all(
                    type(v) is int and v > 0
                    for k, v in values.items()
                    if k != "structured"
                )
                and type(values["structured"]) is int
                and values["structured"] >= 0
                and (values["structured"] == 0) == mode.endswith("_text"),
                "invalid token fields",
            )
            fields.setdefault(encoding, {}).setdefault(mode, Counter()).update(values)
    installation = load("install")
    require(
        installation["status"] == "PASS"
        and installation["active_client_preserved"] is True
        and installation["checks"] >= 7,
        "installation",
    )
    smoke = json.loads((folder / "self-test.json").read_bytes())
    require(smoke["status"] == "PASS" and smoke["rules"] > 0, "self-test")
    scale = load("scale")["results"]
    require(
        [r["files"] for r in scale] == [1000, 10000, 100000]
        and all(r["parity"] for r in scale),
        "scale parity",
    )
    latency = load("latency")
    require(
        latency["files"] == 10000
        and latency["invalidated"]
        and latency["partial_static_gate"]["status"] == "PASS"
        and all(
            latency[n]["runs"] >= 30
            for n in ["range", "warm_impact", "partial_static_gate"]
        ),
        "insufficient timings",
    )
    return dict(
        binary_sha256=digest,
        fixture_sha256=native["fixture_sha256"],
        coverage=totals,
        checks=dict(Counter(resolved.values())),
        unverified=[list(k) for k, v in sorted(resolved.items()) if v != "PASS"],
        client_totals=costs,
        local_token_fields=fields,
        source_parity=dict(
            files=len(matched),
            hunks=sum(r["hunks"] for r in matched),
            multi=sum(r["hunks"] > 1 for r in matched),
            syntax=dict(Counter(r["status"] for r in comparisons)),
        ),
        source_control=dict(Counter(r["status"] for r in checks)),
        holdout=300 - len(dev),
        replay_accepted=sum(r["accepted"] for r in replay["results"]),
        replay_unscored=replay["unreplayable"],
    )


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--binary", type=Path, default=ROOT / "target/release/slopgate.exe")
    p.add_argument(
        "--folder", type=Path, default=ROOT / "docs/benchmarks/implementation"
    )
    p.add_argument(
        "--write",
        action="store_true",
        help="create a new ledger in an unpublished folder",
    )
    args = p.parse_args()
    ledger = args.folder / "ledger.json"
    summary = evidence(args.folder, args.binary)
    from live.report import compare

    for name in ("paired", "grouped"):
        historical = json.loads((args.folder / (name + ".json")).read_bytes())
        recomputed = json.loads(json.dumps(compare(historical)))
        require(recomputed == historical["comparison"], name + " live metrics changed")
    summary["artifacts"] = {
        f.name: sha(f) for f in sorted(args.folder.glob("*.json")) if f != ledger
    }
    if args.write:
        with ledger.open("x", encoding="utf8") as out:
            json.dump(summary, out, indent=2)
            out.write("\n")
    else:
        require(
            json.loads(ledger.read_text(encoding="utf8")) == summary,
            "ledger or artifact changed",
        )
    print("Evidence consistency OK", summary["checks"])


if __name__ == "__main__":
    main()
