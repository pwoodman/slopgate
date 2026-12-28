"""Small model-based checks for trusted unittest suites. Standard library only."""
from copy import deepcopy
from itertools import islice, product
from random import Random
import unittest
import sys


def interaction_sequences(alphabet, *, prefixes=((),), recovery=()):
    """Cross every ordered action pair after each chosen setup, then check recovery.

    A setup can establish several active guards (full, sealed, etc.). Include
    invalid inputs in the alphabet. Bound both iterators and total work.
    """
    actions = tuple(islice(alphabet, 9))
    setups = tuple(tuple(islice(p, 9)) for p in islice(prefixes, 9))
    tail = tuple(islice(recovery, 5))
    if not 1 <= len(actions) <= 8 or not 1 <= len(setups) <= 8:
        raise ValueError("Choose 1..8 actions and 1..8 setup paths")
    if any(len(p) > 8 for p in setups) or len(tail) > 4:
        raise ValueError("Use at most 8 setup and 4 recovery operations")
    if len(actions)**2 * len(setups) > 256:
        raise ValueError("At most 256 interaction cases per suite")
    return tuple(deepcopy(p + pair + tail)
                 for p in setups for pair in product(actions, repeat=2))


def interaction_suite(*, host, make, initial, model, apply, observe, alphabet,
                      prefixes=((),), recovery=(), group="Interactions", trace_calls=False):
    """Create separately reported unittest methods. model() makes a fresh oracle."""
    cases = interaction_sequences(alphabet, prefixes=prefixes, recovery=recovery)

    def method(path):
        def run(self):
            check_sequence(self, make, initial, model(), apply, observe, path, trace_calls=trace_calls)
        return run

    return type(group, (unittest.TestCase,), {
        "__module__": host,
        **{f"test_path_{i:03d}": method(path) for i, path in enumerate(cases)},
    })


def operation_sequences(alphabet, *, seed, count=12, length=9):
    """Produce replayable histories, including reordered and repeated operations.

    Use separate seeds for development and evaluation. Generate each history
    once, outside the subject under test, and reset both systems between runs.
    """
    if not alphabet or not 1 <= count <= 256 or not 3 <= length <= 256:
        raise ValueError("Supply actions, count 1..256 and length 3..256")
    rng = Random(seed)
    choices = tuple(alphabet)
    result = []
    for i in range(count):
        if i % 4 == 0:
            # Mix without replacement to exercise the whole alphabet when possible.
            actions = []
            while len(actions) < length + i:
                actions.extend(rng.sample(choices, min(len(choices), length + i - len(actions))))
        elif i % 4 == 1:
            actions = list(reversed(result[-1])) + [rng.choice(choices)]
        else:
            actions = rng.choices(choices, k=length + i)
            if i % 4 == 2:
                # A, B, A exposes stale state and repeated rejections.
                actions[2] = actions[0]
                actions[-1] = actions[-2]
        result.append(tuple(deepcopy(actions)))
    return result


def returned(value):
    return ("return", value)


def raised(error, *args):
    return ("raise", error, args)


def check_sequence(test, make, initial, transition, apply, observe, actions, *, trace_calls=False):
    """Compare the public result and observable state after every operation.

    transition(state, action) returns (next_state, returned(value) or raised(...)).
    observe(subject) must project the real object onto that same state shape.
    Keep the model independent of the implementation. A rejected operation can
    explicitly leave state unchanged, and subsequent operations still execute.
    """
    subject = make()
    state = deepcopy(initial)
    prefix = []
    calls = []
    last_writer = None

    def track(frame, event, _):
        if event == "call" and len(calls) < 12 and frame.f_locals.get("self") is subject:
            calls.append(type(subject).__name__ + "." + frame.f_code.co_name)

    def compare(kind, expected, actual):
        # Exact types matter for booleans, numeric sentinels and sequence types.
        def equal(a, b):
            if type(a) is not type(b):
                return False
            if isinstance(a, (list, tuple)):
                return len(a) == len(b) and all(equal(x, y) for x, y in zip(a, b))
            if isinstance(a, dict):
                return a.keys() == b.keys() and all(equal(a[k], b[k]) for k in a)
            return a == b

        if not equal(expected, actual):
            detail = f" | Step {len(prefix)}"
            if calls:
                detail += " | Operation " + calls[0]
                if len(calls) > 1:
                    detail += " | Helpers " + ", ".join(calls[1:4])
            if last_writer:
                detail += " | Last state change " + last_writer
            if prefix:
                detail += f" | Before {before!r} | Expected state {state!r}, observed {observed!r}"
            test.fail(f"{kind} after {prefix!r} expected {expected!r}, observed {actual!r}" + detail)

    compare("initial state", state, observe(subject))
    for action in actions:
        before = deepcopy(state)
        calls.clear()
        prefix.append(deepcopy(action))
        state, expected = transition(deepcopy(state), deepcopy(action))
        tracing = trace_calls and sys.getprofile() is None
        if tracing:
            sys.setprofile(track)
        try:
            result = returned(apply(subject, deepcopy(action)))
        except Exception as error:
            result = raised(type(error), *error.args)
        finally:
            if tracing:
                sys.setprofile(None)
        observed = observe(subject)
        if before != observed:
            last_writer = (calls[0] if calls else "operation") + f" at step {len(prefix)}"
        compare("result", expected, result)
        compare("state", state, observed)
    if not prefix:
        raise ValueError("Supply at least one operation")
