"""Run bounded coordinated repairs on the original transfer failures using public inputs only."""
import json
import tempfile
import time
from pathlib import Path
from types import SimpleNamespace

from coordinated_feedback import SYSTEM, diagnostic, failures, focus, method
from scoped_edit import evaluate, outcomes, parse_bundle
from trial import check, digest, session, write


def counterexample(case, turn):
    """Carry a newly broken public assertion through rollback, without exposing reserved cases."""
    failed = failures(turn["public_log"])
    if not failed:
        return ""
    lost = {k: body for k, body in failed.items() if turn["before"].get(k) == "ok"}
    name = focus(lost or failed)
    gained = [k.split(".")[-1] for k, v in turn["after"].items()
              if v == "ok" and turn["before"][k] != "ok"]
    detail = diagnostic(case, name, failed[name])
    label = "Previously passing public case broken by your last edit" if lost else "Unresolved public case"
    return (f"\n{label}\n{method(case.public, name)}\n{detail}\n"
            f"Keep the improvements to {gained[:4]}. The original source was restored. "
            "Submit the complete corrected bundle against the original definitions.")


def coordinated_attempt(judge, client, task, source, binary, *, max_turns=2, budget=1800,
                        show_regression=True):
    check(1 <= max_turns <= 2 and 0 < budget <= 1800, "invalid repair budget")
    start = time.monotonic()
    name = task["ex"].replace("-", "_")
    case = SimpleNamespace(name=name, public=task["public"])
    target, caller = name + ".py", name + "_test.py"
    count = task["counts"][0]
    public = case.public.encode()
    observed = judge.test(name, source, public, details=True)
    before = outcomes(observed, count)
    check(before and not observed["green"], "missing baseline failure")
    current, retained, turns, remaining = before, False, [], budget
    reason = "initial"
    for step in range(max_turns):
        problems = failures(observed["log"])
        check(problems.keys() == {k for k, v in current.items() if v != "ok"}, "incomplete failure list")
        chosen = focus(problems)
        # Each attempt starts at the last retained version, even after a rejected edit.
        with tempfile.TemporaryDirectory() as temp, session(binary, Path(temp), timeout=90) as (call, send, _):
            root = Path(temp)
            write(root, {target: source, caller: case.public})
            call("begin_task", title="Coordinate public repairs", scope=[target, caller])
            args = dict(kind="repair", target=target, caller=caller, sample=problems[chosen][:16384],
                        detail="minimal" if not step else "focused")
            report = call("probe", **args)
            check(report["expected_hash"] == digest(root/target), "stale source")
            hints = {k: report[k] for k in ("candidates", "dependencies", "contracts")}
            if report.get("behavior"):
                hints["behavior"] = report["behavior"]
            context = (f"Specification\n{task['docs']}\nCurrent implementation\n{source}\nPublic failures\n"
                       + "\n".join(diagnostic(case, k, problems[k]) for k in sorted(problems))
                       + "\nPublic example\n" + method(case.public, chosen)
                       + "\nMCP hypotheses\n" + json.dumps(hints, separators=(",", ":")))
            if "behavior" in hints:
                context += ("\nReason through the entire lifecycle before editing. Derive state from the "
                            "operation sequence, including boundaries and interrupted operations. "
                            "Distinguish input order, processing order and required output order. "
                            "Use existing definitions only. Never invent helpers or submit a class.")
            if step:
                context += ("\n" + {"remaining_failure": "Preserve the previous fixes. Repair the remaining failures.",
                                     "invalid_bundle": "Invalid bundle. Give one complete definition per symbol once.",
                                     "guard_format": "The guard rejected the entire bundle. Nothing changed. "
                                                     "Omit unchanged definitions. Edit only existing functions and "
                                                     "methods. Never submit classes or add new methods.",
                                     "rejected": "Candidate rejected. Choose a different repair and preserve passing tests."
                                     }[reason])
                if reason == "guard_format":
                    context += "\nGuard diagnostic\n" + guard["message"]
            messages = [dict(role="system", content=SYSTEM), dict(role="user", content=context)]
            if step and reason == "rejected" and show_regression:
                example = counterexample(case, turns[-1])
                if example:
                    previous = turns[-1]["response"]["choices"][0]["message"]["content"]
                    messages.extend([dict(role="assistant", content=previous), dict(role="user", content=example)])
            reply = client.ask(messages, [], min(1100, remaining), 380, seed=43, temperature=0)
            remaining -= reply["usage"]["completion_tokens"]
            decision = evaluate(judge, name, source, public, current, count, root, send, target,
                                report["expected_hash"], parse_bundle(reply["choices"][0]))
            turns.append(dict(request=messages, response=reply, before=current, reason=reason,
                              probe=dict(arguments=args, result=report), **decision))
        if decision["kept"]:
            replay = judge.test(name, decision["source"], public, details=True)
            stable = (outcomes(replay, count) == decision["after"] and
                      failures(replay["log"]) == failures(decision["public_log"]))
            turns[-1]["reproduced"] = stable
            if not stable:
                turns[-1].update(kept=False, rejection="candidate changed on replay")
                break
            source, current, observed, retained = decision["source"], decision["after"], replay, True
            if replay["green"]:
                break
            reason = "remaining_failure"
        elif decision["rejection"] == "invalid or incomplete edit bundle":
            reason = "invalid_bundle"
        elif decision["rejection"] == "patch guard":
            guard = decision["patch"].get("structuredContent", {})
            if guard.get("code") != "repair" or guard.get("message") not in {
                "No change. Recheck the failing call.", "Use the exact function or Class.method name."
            }:
                break
            reason = "guard_format"
        elif decision.get("after"):
            reason = "rejected"
        else:
            break
    return dict(ex=task["ex"], source=source, before=before, after=current, kept=retained, turns=turns,
                rejection=turns[-1].get("rejection") if not retained else None,
                seconds=time.monotonic()-start, tokens=sum(t["response"]["usage"]["total_tokens"] for t in turns))
