"""Transport and public-result checks for scoped Python edits."""
import re


def unfence(text):
    lines = text.strip("\r\n").splitlines()
    if len(lines) >= 2 and lines[0].strip() in ("\x60\x60\x60", "\x60\x60\x60python", "\x60\x60\x60py") and lines[-1].strip() == "\x60\x60\x60":
        lines = lines[1:-1]
    return "\n".join(lines)


def parse_edit(choice):
    """Read a name label without touching method indentation or guessing scope."""
    if choice["finish_reason"] != "stop":
        return None
    label, _, text = unfence(choice["message"]["content"] or "").partition("\n")
    match = re.fullmatch(r"#\s*(?:(?:function|method)\s+)?(\w+(?:\.\w+)?)", label.strip())
    body = unfence(text)
    if not match or not body or not all(n.isidentifier() for n in match[1].split(".")):
        return None
    # SlopGate independently verifies that the named definition and signature match.
    return match[1], body


def parse_bundle(choice):
    """Read one complete reply containing up to twelve qualified definitions."""
    if choice["finish_reason"] != "stop":
        return []
    text = unfence(choice["message"]["content"] or "")
    headers = list(re.finditer(r"^# edit: ([^\s]+)[ \t]*$", text, re.M))
    if not headers or headers[0].start() != 0 or len(headers) > 12:
        return []
    edits = []
    for i, header in enumerate(headers):
        symbol = header[1]
        names = symbol.split(".")
        end = headers[i + 1].start() if i + 1 < len(headers) else len(text)
        body = unfence(text[header.end():end])
        if len(names) > 2 or not all(name.isidentifier() for name in names) or not body.strip():
            return []
        edits.append((symbol, body))
    return edits if len({name for name, _ in edits}) == len(edits) else []


def outcomes(result, count):
    matches = re.findall(r"^test\S+ \(([^)\n]+)\) \.\.\. (ok|FAIL|ERROR)$",
                         result["log"], re.M)
    states = dict(matches)
    ok = bool(states) and all(v == "ok" for v in states.values())
    if not (count == result["count"] == len(matches) == len(states) and
            result["exit"] == (0 if ok else 1) and result["green"] == ok):
        return {}
    if not ok:
        totals = ", ".join(f"{label}={n}" for label, value in [("failures", "FAIL"), ("errors", "ERROR")]
                           if (n := list(states.values()).count(value)))
        if not result["log"].rstrip().endswith(f"FAILED ({totals})"):
            return {}
    return states


def accept(before, after):
    return (bool(before) and before.keys() == after.keys()
            and all(after[k] == "ok" for k in before if before[k] == "ok")
            and any(after[k] == "ok" for k in before if before[k] != "ok"))


def evaluate(judge, exercise, source, public, before, count, root, send, target, expected_hash, edits):
    """Apply in a disposable worktree and retain only a strict public improvement."""
    result = dict(source=source, kept=False)
    if not edits:
        return dict(result, rejection="invalid or incomplete edit bundle")
    primary, *others = [dict(path=target, expected_hash=expected_hash, symbol=symbol, replace=body)
                        for symbol, body in edits]
    if others:
        primary["also"] = others
    patch = send("tools/call", dict(name="patch_exact", arguments=primary))
    result["patch"] = patch
    if patch.get("isError"):
        return dict(result, rejection="patch guard")
    candidate = (root / target).read_bytes().decode("utf8")
    run = judge.test(exercise, candidate, public, details=True)
    after = outcomes(run, count)
    result.update(after=after, candidate=candidate, public_tail=run["tail"], public_log=run["log"])
    if accept(before, after) and all(after[k] != "ERROR" for k, v in before.items() if v == "FAIL"):
        return dict(result, kept=True, source=candidate)
    return dict(result, rejection="no strict public improvement, regression, or incomplete run")
