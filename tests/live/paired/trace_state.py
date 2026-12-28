"""Trusted guest runner for explicitly selected public unittest cases."""
import json
import math
import sys
import unittest
from collections import deque
from itertools import islice


def snapshot(value, module, depth=0):
    kind = type(value)
    if value is None or kind is bool:
        return value
    if kind is float:
        return value if math.isfinite(value) else str(value)
    if kind is int:
        return value if value.bit_length() <= 80 else "<large int>"
    if kind is str:
        return value if len(value) <= 80 else value[:80] + "…"
    if kind in (bytes, bytearray):
        return {"type": kind.__name__, "size": len(value), "prefix": list(value[:8])}
    if depth == 3:
        return f"<{kind.__name__}>"
    if kind in (list, tuple):
        items = [snapshot(item, module, depth + 1) for item in value[:6]]
        return items + ([f"<{len(value) - 6} more>"] if len(value) > 6 else [])
    if kind is dict:
        fields = {k[:48]: snapshot(v, module, depth + 1)
                  for k, v in islice(value.items(), 6) if type(k) is str}
        return fields if len(value) <= 6 else {"fields": fields, "size": len(value)}
    if kind.__module__ == module:
        try:
            fields = object.__getattribute__(value, "__dict__")
        except AttributeError:
            pass
        else:
            return {"type": kind.__name__, "fields": snapshot(fields, module, depth + 1)}
    return f"<{kind.__name__}>"


def run(module, ids):
    source = f"/work/{module}.py"
    head = []
    tail = deque(maxlen=12)
    frames = {}
    traces = {}

    def record(row):
        if len(head) < 6:
            head.append(row)
        else:
            tail.append(row)

    def trace(frame, event, arg):
        if frame.f_code.co_filename != source:
            return None
        symbol = frame.f_code.co_qualname
        line = frame.f_lineno
        if event == "call":
            frames[frame] = (line, {})
        previous, old = frames[frame]
        values = {k: snapshot(v, module) for k, v in islice(frame.f_locals.items(), 12)}
        changed = {k: {"after": v, **({"before": old[k]} if k in old else {})}
                   for k, v in values.items() if k not in old or v != old[k]}
        row = {"symbol": symbol, "line": line, "event": event}
        if event == "call" and frame.f_back and frame.f_back.f_code.co_filename == f"/work/{module}_test.py":
            row["public_line"] = frame.f_back.f_lineno
        if event == "line":
            row.update(event="state", line=previous)
        if changed:
            row["changes"] = changed
        removed = sorted(old.keys() - values.keys())
        if removed:
            row["removed"] = removed
        if event == "return":
            row["value"] = snapshot(arg, module)
            frames.pop(frame)
        elif event == "exception":
            row["type"] = arg[0].__name__
        if event != "return":
            frames[frame] = (line, values)
        if event != "line" or changed or removed:
            record(row)
        return trace

    class PublicResult(unittest.TextTestResult):
        def startTest(self, test):
            super().startTest(test)
            sys.settrace(trace)

        def stopTest(self, test):
            sys.settrace(None)
            traces[test.id()] = head + list(tail)
            head.clear()
            tail.clear()
            frames.clear()
            super().stopTest(test)

    suite = unittest.defaultTestLoader.loadTestsFromNames(ids)
    result = unittest.TextTestRunner(verbosity=2, resultclass=PublicResult).run(suite)
    print(json.dumps(traces, ensure_ascii=True, separators=(",", ":")))
    sys.exit(0 if result.wasSuccessful() else 1)


if __name__ == "__main__":
    run(sys.argv[1], sys.argv[2:])
