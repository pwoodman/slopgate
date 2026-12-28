"""Small deterministic sequence checks for a project's public Python contracts.

The project chooses operations, observable fields and expected behavior. Only
include values that may be returned to a model in diagnostic output.
"""

from copy import deepcopy
from itertools import islice, product


def boundaries(low, high):
    """Sample the two limits and their immediate neighbors, without duplicates."""
    if low > high:
        raise ValueError("Expected low <= high")
    return tuple(dict.fromkeys(x + d for x in (low, high) for d in (-1, 0, 1)))


def _sequences(operations):
    choices = tuple(islice(operations, 9))
    if not 1 <= len(choices) <= 8:
        raise ValueError("Choose 1 to 8 public operations")
    yield ()
    for op in choices:
        yield (op,)
    for a, b in product(choices, repeat=2):
        yield (a, b)
        yield (a, b, a)
    if len(choices) > 2:
        yield choices
        yield choices[::-1]


def _short(value, limit=180):
    text = repr(value)
    return text if len(text) <= limit else text[:limit - 3] + "..."


def _walk(factory, sequence, step, snapshot):
    subject = factory()
    previous = {}
    missing = object()
    for i in range(len(sequence) + 1):
        op = sequence[i - 1] if i else None
        if i:
            step(subject, deepcopy(op))
        current = deepcopy(snapshot(subject))
        if not isinstance(current, dict):
            raise TypeError("snapshot must return a dictionary of public fields")
        changes = []
        for key in dict.fromkeys([*previous, *current]):
            old, new = previous.get(key, missing), current.get(key, missing)
            if old is missing or new is missing or old != new:
                left = "<absent>" if old is missing else _short(old, 60)
                right = "<absent>" if new is missing else _short(new, 60)
                changes.append(f"{key} {left} -> {right}")
        label = _short(op, 80) if i else "initial"
        delta = ", ".join(changes)[:260] or "unchanged"
        yield i, current, f"{i} {label} | {delta}"
        previous = current


def check_sequences(factory, operations, step, snapshot, expected):
    """Raise on the first failing prefix. expected(prefix) is an independent oracle."""
    for sequence in _sequences(operations):
        history = []
        index = 0
        try:
            for i, actual, delta in _walk(factory, sequence, step, snapshot):
                index = i
                history.append(delta)
                wanted = expected(deepcopy(sequence[:i]))
                if actual != wanted:
                    raise AssertionError(f"expected {_short(wanted)}, got {_short(actual)}")
                index += 1
        except Exception as exc:
            prefix = _short(sequence[:index])
            trace = "\n".join(history[-3:])
            raise AssertionError(
                f"Counterexample: {prefix} at step {index}\n{trace}\n"
                f"{type(exc).__name__}: {_short(str(exc))}"
            ) from exc


def trace_sequence(factory, sequence, step, snapshot):
    """Print a fixed diagnostic path. This does not assert correctness."""
    selected = tuple(islice(sequence, 9))
    if len(selected) > 8:
        raise ValueError("Choose at most 8 operations")
    for _, _, delta in _walk(factory, selected, step, snapshot):
        print(delta[:145], flush=True)
