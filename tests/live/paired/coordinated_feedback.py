"""Stable, public-only inputs for the coordinated repair experiment."""
import ast
import re
from textwrap import dedent


SYSTEM = (
    "Repair Python using the specification and public tests. Return only changed definitions, "
    "each preceded by an unindented # edit: name line. Use the exact qualified name "
    "(Class.method for methods). Paste a complete unindented def with its original signature "
    "after each label. Coordinate edits across definitions. Preserve passing behavior. "
    "No prose or markdown."
)
MAX_EVIDENCE_BYTES = 420
PROMPT_RATIO = 1.5
HEADER = re.compile(r"^(?:FAIL|ERROR): \S+ \(([^)\n]+)\)\n-+\n", re.M)


def failures(log):
    """Keep the traceback for the probe, excluding test listings, timings and totals."""
    chunks = HEADER.split(log.replace("\r\n", "\n"))
    result = {}
    for name, body in zip(chunks[1::2], chunks[2::2]):
        result[name] = re.split(r"^(?:={10,}|-{10,})$", body, maxsplit=1, flags=re.M)[0].strip()
    return result


def diagnostic(case, name, body):
    lines = case.public.splitlines()
    frame = re.search(r'File "/work/' + re.escape(case.name) + r'_test.py", line (\d+)', body)
    statement = lines[int(frame[1]) - 1].strip() if frame and 0 < int(frame[1]) <= len(lines) else ""
    errors = re.findall(r"^\w+(?:Error|Exception)(?:: .*)?$", body, re.M)
    message = errors[-1] if errors else body.rpartition("\n")[2]
    if message.startswith("AssertionError: "):
        message = re.sub(r"^(?:Lists|Tuples|Dicts|Sequences) differ: ", "",
                         message.removeprefix("AssertionError: "))
        if " != " in message or " is not " in message:
            actual, expected = re.split(r" != | is not ", message, maxsplit=1)
            message = f"expected {expected}, actual {actual}"
        elif message.endswith(" not raised"):
            message = f"expected {message.removesuffix(' not raised')}, actual no exception"
    elif statement:
        message = "actual " + message
    return f"{name.rsplit('.', 1)[-1]} | {statement} | {message[:240]}"


def method(tests, name):
    cls, func = name.split(".")[-2:]
    for node in ast.parse(tests).body:
        if isinstance(node, ast.ClassDef) and node.name == cls:
            for child in node.body:
                if isinstance(child, ast.FunctionDef) and child.name == func:
                    return dedent("\n".join(tests.splitlines()[child.lineno - 1:child.end_lineno]))
    raise ValueError(f"Unknown public method {name}")


def focus(problems):
    # Prefer a concrete value mismatch, then a missing exception, then a traceback.
    return min(problems, key=lambda k: (" != " not in problems[k], "AssertionError" not in problems[k], k))


def transition(events):
    """Show the first changed input of the last mutating call, skipping setup."""
    fallback = ""
    mutation = ""
    current = None
    for event in events:
        symbol = event["symbol"]
        if symbol.endswith(".__init__"):
            continue
        if event["event"] == "call":
            if event.get("public_line"):
                current = None
            continue
        location = f"{symbol} line {event['line']}"
        for key, change in event.get("changes", {}).items():
            if not isinstance(change.get("before"), (list, dict)):
                continue
            if current is None:
                current = (symbol, key, change["before"])
            if current[:2] == (symbol, key):
                old, new = current[2], change["after"]
                if old == new:
                    old = change["before"]
                if key == "self":
                    old, new = old["fields"], new["fields"]
                mutation = f"{location} {key} {old!r} -> {new!r}"
        if event["event"] == "exception":
            fallback = f"{location} raised {event['type']}"
        if event["event"] == "return" and event.get("value") is not None:
            fallback = f"{location} returned {event['value']!r}"
    return mutation or fallback


def compact(evidence):
    dependencies = evidence["dependencies"]
    suspects = evidence["candidates"][:2]
    ranked = [f"{row['symbol']} ({row['reason']})" for row in suspects if row.get("reason")]
    links = [f"{row['symbol']} -> {call['symbol']}"
             for row in dependencies for call in row["calls"]][:2]
    if not links and not ranked:
        links = [row["symbol"] for row in evidence["candidates"]][:3]
    summary = f"\n{evidence['focus'].split('.')[-1]} | " + ", ".join(ranked + links)
    events = evidence["public_state_trace"].get(evidence["focus"], [])
    if change := transition(events):
        summary += "\nObserved " + change
    plan = evidence.get("behavior", {})
    for link in plan.get("shared_state", [])[:1]:
        summary += "\n" + link["field"] + " shared by " + ", ".join(link["writers"] + link["observers"])
    for question in plan.get("checks", []):
        if len((summary + "\n" + question).encode()) <= MAX_EVIDENCE_BYTES:
            summary += "\n" + question
    return summary.encode()[:MAX_EVIDENCE_BYTES].decode(errors="ignore")


def initial(case, before, problems, evidence, contracts, client):
    common = sorted(k for k in problems if ".Public." in k)
    content = (f"Specification\n{case.spec}\nImplementation\n{case.source}"
               f"\nPublic tests\n{case.examples}\nPublic failures\n" +
               "\n".join(diagnostic(case, k, problems[k]) for k in common))
    if evidence:
        # Measure with the running model's tokenizer. Leave the shared system
        # message and chat wrappers out of the allowance.
        def tokens(body):
            return len(client.request("/tokenize", {"content": body, "add_special": False})["tokens"])

        limit = int(tokens(content) * PROMPT_RATIO)
        extra = compact(evidence)
        if tokens(content + extra) <= limit:
            content += extra
        if contracts:
            checks = sorted((k for k in before if ".Contracts." in k),
                            key=lambda k: (before[k] == "ok", k))
            for k in checks:
                outcome = diagnostic(case, k, problems[k]) if k in problems else f"{k.split('.')[-1]} ok"
                label = f"\nPublic contract | {outcome}"
                example = label + "\n" + method(case.public, k)
                if tokens(content + example) <= limit:
                    content += example
                elif tokens(content + label) <= limit:
                    content += label
    return [dict(role="system", content=SYSTEM), dict(role="user", content=content)]


def retry(case, source, problems):
    name = focus(problems)
    content = (f"Specification\n{case.spec}\nCurrent implementation\n{source}"
               f"\nOne remaining public failure\n{method(case.public, name)}\n"
               f"{diagnostic(case, name, problems[name])}\n"
               "Fix this failure without undoing earlier fixes. Submit only new changes.")
    return [dict(role="system", content=SYSTEM), dict(role="user", content=content)]
