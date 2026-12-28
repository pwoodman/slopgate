"""Deterministic public examples and line traces for trusted Python tests.

Use only with pure, synchronous functions and inputs suitable for model output.
The caller supplies the expected results and any domain-specific variations.
"""

import ast
import hashlib
import json
import operator
import sys
from pathlib import Path


def _scalar(value):
    return value is None or type(value) is bool or (
        type(value) is int and abs(value) < 2**53
    )


def _cases(examples, vary):
    cases = {}

    def add(args, expected):
        if (type(args) is not tuple or len(args) > 8 or
                not all(map(_scalar, args)) or not _scalar(expected)):
            raise ValueError("Use up to eight positional integers, booleans or None")
        # True and 1 are different public inputs even though they compare equal.
        key = tuple((type(x), x) for x in args)
        if key in cases:
            old = cases[key][1]
            if type(old) is not type(expected) or old != expected:
                raise ValueError("Conflicting expectations for the same input")
        cases[key] = (args, expected)

    for i, (args, expected) in enumerate(examples):
        if i >= 16:
            raise ValueError("Supply at most 16 public examples")
        add(args, expected)
    if not cases:
        raise ValueError("Supply a public example")
    if vary is not None:
        for args, expected in list(cases.values()):
            for i, (other, wanted) in enumerate(vary(args, expected)):
                if i >= 3:
                    raise ValueError("Use at most three variations per example")
                add(other, wanted)
    return cases.values()


def _observe(subject, args):
    code = subject.__code__
    route = []
    returned = None
    active = None

    def trace(frame, event, value):
        nonlocal active, returned
        if event == "call" and frame.f_code is code and active is None:
            active = frame
        if frame is not active:
            return None
        if event == "line" and len(route) < 12:
            route.append(frame.f_lineno)
        if event == "return":
            returned = frame.f_lineno
        return trace

    previous = sys.gettrace()
    try:
        sys.settrace(trace)
        actual = subject(*args)
    finally:
        sys.settrace(previous)
        active = None
    if not returned or not _scalar(actual):
        raise AssertionError("Expected a traced integer, boolean or None result")
    return actual, returned, route


def _candidate(subject, source, results, first):
    """Try small changes to one return using only observed public values."""
    cases = [r for r in results if r["line"] == first["line"]]
    code = subject.__code__
    names = code.co_varnames[:code.co_argcount]
    if len(cases) < 2 or any(len(r["args"]) != len(names) for r in cases):
        return None
    try:
        text = source.decode("utf-8").splitlines()[first["line"] - 1].strip()
        if len(text) > 120:
            return None
        statement, = ast.parse(text).body
    except (IndexError, ValueError, SyntaxError):
        return None
    if not isinstance(statement, ast.Return):
        return None
    expr = statement.value
    options = set()

    def matches(values, key):
        return all(type(v) is type(r[key]) and v == r[key] for v, r in zip(values, cases))

    def values(node):
        if isinstance(node, ast.Name) and node.id in names:
            return [r["args"][names.index(node.id)] for r in cases]
        if isinstance(node, ast.Constant) and type(node.value) is int and _scalar(node.value):
            return [node.value] * len(cases)
        return None

    if isinstance(expr, ast.Name):
        old = values(expr)
        if old and matches(old, "actual"):
            for i, name in enumerate(names):
                if matches([r["args"][i] for r in cases], "expected"):
                    options.add(name)
    elif isinstance(expr, ast.BinOp):
        ops = {ast.Add: ("+", operator.add), ast.Sub: ("-", operator.sub),
               ast.Mult: ("*", operator.mul)}
        left, right = values(expr.left), values(expr.right)
        if (not left or not right or type(expr.op) not in ops or
                not all(type(n) is int for n in left + right)):
            return None
        original = ops[type(expr.op)][1]
        if not matches([original(a, b) for a, b in zip(left, right)], "actual"):
            return None
        x, y = ast.unparse(expr.left), ast.unparse(expr.right)
        for sign, op in ops.values():
            if matches([op(a, b) for a, b in zip(left, right)], "expected"):
                options.add(f"{x} {sign} {y}")
        if matches([b - a for a, b in zip(left, right)], "expected"):
            options.add(f"{y} - {x}")
    elif (isinstance(expr, ast.Compare) and len(expr.ops) == 1 and
          isinstance(expr.ops[0], (ast.Eq, ast.NotEq)) and
          all(isinstance(n, (ast.Compare, ast.Name, ast.Load, ast.Constant, ast.Eq,
                             ast.NotEq, ast.BinOp, ast.Mod, ast.Add, ast.Sub, ast.Mult))
              for n in ast.walk(expr)) and
          all(type(r["actual"]) is bool and r["actual"] is not r["expected"]
              and type(r["expected"]) is bool for r in cases)):
        expr.ops[0] = ast.NotEq() if isinstance(expr.ops[0], ast.Eq) else ast.Eq()
        options.add(ast.unparse(expr))
    if len(options) == 1:
        return "return " + options.pop()
    return None


def check_examples(subject, examples, *, vary=None):
    """Check (argument tuple, expected) pairs and bounded, independent variations.

    vary(args, expected) yields up to three more pairs per seed. It must use
    the public contract, never the output of the implementation being checked.
    """
    cases = _cases(examples, vary)
    source = Path(subject.__code__.co_filename).read_bytes()
    digest = hashlib.sha256(source).hexdigest()
    results = []
    for args, expected in cases:
        actual, line, route = _observe(subject, args)
        results.append(dict(args=args, expected=expected, actual=actual, line=line, path=route))

    def failed(row):
        a, b = row["actual"], row["expected"]
        return type(a) is not type(b) or a != b

    first = next(filter(failed, results), results[0])
    selected = [first]
    # Prioritize a witness against a constant replacement on the failing path.
    for row in results:
        if row["line"] == first["line"] and (
                type(row["expected"]) is not type(first["expected"]) or
                row["expected"] != first["expected"]):
            selected.append(row)
            break
    for row in results:
        if not failed(row) and row not in selected:
            selected.append(row)
            break
    data = dict(hash=digest, symbol=subject.__qualname__, count=len(results), rows=selected)
    if failed(first):
        data["candidate"] = _candidate(subject, source, results, first)
    print("SLOPGATE_EXAMPLES " + json.dumps(data, separators=(",", ":")), flush=True)
    if failed(first):
        raise AssertionError(
            f"Counterexample: {subject.__qualname__}{first['args']} expected "
            f"{first['expected']!r}, observed {first['actual']!r} at line {first['line']}"
        )
