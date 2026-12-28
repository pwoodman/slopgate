"""Synthetic API specifications, small starters and independent state models."""
from dataclasses import dataclass
from pathlib import Path
import sys
from textwrap import dedent

sys.path.insert(0, str(Path(__file__).resolve().parents[3]/"install"))
from behavior_cases import operation_sequences


@dataclass(frozen=True)
class Scenario:
    name: str
    spec: str
    source: str
    public: str
    model: str
    reference: str
    alphabet: tuple
    examples: tuple

    def tests(self, sequences, group):
        # Only the guest gets this code. The solver sees public failure messages.
        helper = Path(__file__).resolve().parents[3] / "install/behavior_cases.py"
        methods = "".join(
            f"    def test_{group}_{index:02d}(self):\n"
            f"        check_sequence(self, make, initial, model(), apply, observe, {actions!r})\n"
            for index, actions in enumerate(sequences))
        return (helper.read_text(encoding="utf8") + "\n" + self.model +
                f"\nclass {group}(unittest.TestCase):\n" + methods)

    def reserved(self, seed):
        # Longer than every development sequence, distinct within this exercise.
        result = operation_sequences(self.alphabet, seed=seed)
        if len(set(result)) != len(result) or set(result).intersection(self.examples):
            raise ValueError("duplicate sequence")
        return result


def scenario(name, spec, source, public, model, reference, alphabet, examples):
    def code(s):
        return dedent(s).lstrip()
    return Scenario(name, " ".join(spec.split()), code(source), code(public), code(model),
                    code(reference), tuple(alphabet), tuple(examples))


LANE = scenario("dispatch_lane", """
    Lane holds unique string IDs with integer priorities. push(key, rank) appends a new item,
    returns None and rejects duplicate IDs with KeyError(key). pull() removes and returns
    the highest priority ID, oldest first on ties, or None when empty. waiting() returns
    a tuple of IDs in original arrival order. Rejected operations leave the lane unchanged.
    A removed ID may be queued again.
""", """
    class Lane:
        def __init__(self):
            self.jobs = []

        def push(self, key, rank):
            self.jobs.append((key, rank))
            if self.waiting().count(key) > 1:
                raise KeyError(key)

        def pull(self):
            if self.jobs:
                self.jobs.sort(key=lambda item: item[1])
                return self.jobs.pop()[0]

        def waiting(self):
            return tuple(sorted(key for key, rank in self.jobs))
""", """
    import unittest
    from dispatch_lane import Lane
    class Public(unittest.TestCase):
        def test_empty(self):
            self.assertIsNone(Lane().pull())
        def test_waiting(self):
            lane = Lane()
            lane.push('z', 1)
            lane.push('b', 2)
            self.assertEqual(lane.waiting(), ('z', 'b'))
        def test_priority(self):
            lane = Lane()
            lane.push('a', 1)
            lane.push('b', 2)
            self.assertEqual(lane.pull(), 'b')
""", """
    make = Lane
    initial = ()
    def observe(lane):
        return lane.waiting()
    def apply(lane, action):
        return lane.pull() if action == 'pull' else lane.push(*action)
    def model():
        priorities = {}
        def transition(state, action):
            if action == 'pull':
                if not state:
                    return state, returned(None)
                best = max(priorities.values())
                key = next(k for k in state if priorities[k] == best)
                del priorities[key]
                return tuple(k for k in state if k != key), returned(key)
            key, rank = action
            if key in state:
                return state, raised(KeyError, key)
            priorities[key] = rank
            return state + (key,), returned(None)
        return transition
""", """
    class Lane:
        def __init__(self):
            self.jobs = {}
        def push(self, key, rank):
            if key in self.jobs:
                raise KeyError(key)
            self.jobs[key] = rank
        def pull(self):
            if self.jobs:
                key = max(self.jobs, key=self.jobs.get)
                del self.jobs[key]
                return key
        def waiting(self):
            return tuple(self.jobs)
""", ["pull", "pull", ("a", 2), ("a", 0), ("z", 2), ("m", -1), ("s", 3)],
    [(("z", 1), ("a", 1), "pull"), (("a", 2), ("a", 3), "pull"), (("a", 3), ("z", 2), ("m", 1), "pull")])


METER = scenario("pair_meter", """
    Meter groups positive integer readings. A group ends at two readings or when
    its sum reaches 6, whichever comes first. record(n) raises ValueError(n)
    without changing state if n is nonpositive or would exceed 6 in the current
    group. Otherwise it returns the updated status. undo() removes and returns
    the last accepted reading, restoring exact prior state, or None if empty.
    status() returns (number of closed groups, current open sum).
""", """
    class Meter:
        def __init__(self):
            self.values = []

        def status(self):
            count = len(self.values)
            return count // 2, self.values[-1] if count % 2 else 0

        def record(self, n):
            if n <= 0 or n > 6:
                raise ValueError(n)
            self.values.append(n)
            return self.status()

        def undo(self):
            if self.values:
                return self.values.pop()
""", """
    import unittest
    from pair_meter import Meter
    class Public(unittest.TestCase):
        def test_pair(self):
            m = Meter()
            self.assertEqual(m.record(1), (0, 1))
            self.assertEqual(m.record(3), (1, 0))
        def test_full(self):
            m = Meter()
            self.assertEqual(m.record(6), (1, 0))
        def test_undo(self):
            m = Meter()
            m.record(2)
            self.assertEqual(m.undo(), 2)
            self.assertEqual(m.status(), (0, 0))
""", """
    make = Meter
    initial = (0, 0)
    def observe(m):
        return m.status()
    def apply(m, action):
        return m.undo() if action == "undo" else m.record(action)
    def model():
        history = []
        def transition(state, action):
            if action == "undo":
                if not history:
                    return state, returned(None)
                prior, value = history.pop()
                return prior, returned(value)
            closed, active = state
            if not 1 <= action <= 6-active:
                return state, raised(ValueError, action)
            history.append((state, action))
            new = (closed+1, 0) if active or action == 6 else (closed, action)
            return new, returned(new)
        return transition
""", """
    class Meter:
        def __init__(self):
            self.groups = []
        def status(self):
            if self.groups and len(self.groups[-1]) == 1 and self.groups[-1][0] < 6:
                return len(self.groups) - 1, self.groups[-1][0]
            return len(self.groups), 0
        def record(self, n):
            active = self.status()[1]
            if n <= 0 or n + active > 6:
                raise ValueError(n)
            if active:
                self.groups[-1].append(n)
            else:
                self.groups.append([n])
            return self.status()
        def undo(self):
            if self.groups:
                n = self.groups[-1].pop()
                if not self.groups[-1]:
                    self.groups.pop()
                return n
""", ["undo", "undo", 0, -1, 1, 2, 3, 4, 5, 6, 6, 7],
    [(6, 1, 5, "undo"), (3, 4, 1, "undo"), ("undo", 2, 0, 4)])


ROSTER = scenario("roster", """
    Board maintains unique labels with integer scores. put(label, score)
    inserts or replaces and returns the previous score or None. Replacing
    retains original arrival precedence. drop(label) removes and returns
    the score or raises KeyError(label) without mutation. An ID inserted
    again gets fresh precedence. ranks() returns a tuple of labels by
    decreasing score then increasing arrival time, without changing state.
""", """
    class Board:
        def __init__(self):
            self.entries = []

        def put(self, label, score):
            previous = None
            for item in self.entries:
                if item[0] == label:
                    self.entries.remove(item)
                    previous = item[1]
                    break
            self.entries.append((label, score))
            return previous

        def drop(self, label):
            for i, item in enumerate(self.entries):
                if item[0] == label:
                    return self.entries.pop(i)[1]

        def ranks(self):
            self.entries.sort(key=lambda item: item[1], reverse=True)
            return tuple(label for label, score in self.entries)
""", """
    import unittest
    from roster import Board
    class Public(unittest.TestCase):
        def test_missing(self):
            with self.assertRaises(KeyError):
                Board().drop("a")
        def test_order(self):
            b = Board()
            b.put("a", 2)
            b.put("b", 4)
            self.assertEqual(b.ranks(), ("b", "a"))
        def test_replace(self):
            b = Board()
            b.put("x", 3)
            self.assertEqual(b.put("x", 1), 3)
""", """
    make = Board
    initial = ()
    def observe(b):
        return b.ranks()
    def apply(b, action):
        return b.drop(action) if isinstance(action, str) else b.put(*action)
    def model():
        history = []
        scores = {}
        def transition(state, action):
            if isinstance(action, str):
                if action not in scores:
                    return state, raised(KeyError, action)
                previous = scores.pop(action)
                history.remove(action)
            else:
                name, score = action
                previous = scores.get(name)
                if name not in scores:
                    history.append(name)
                scores[name] = score
            ranked = tuple(name for level in sorted(set(scores.values()), reverse=True)
                           for name in history if scores[name] == level)
            return ranked, returned(previous)
        return transition
""", """
    class Board:
        def __init__(self):
            self.scores = {}
        def put(self, label, score):
            previous = self.scores.get(label)
            self.scores[label] = score
            return previous
        def drop(self, label):
            return self.scores.pop(label)
        def ranks(self):
            return tuple(sorted(self.scores, key=self.scores.get, reverse=True))
""", ["a", "z", "b", ("a", 0), ("z", 0), ("b", 1), ("a", 1), ("z", -1), ("b", -1)],
    [(("z", 1), ("a", 2), ("z", 2)), (("a", 4), ("b", 4), "a", ("a", 4)), (("a", 1), "b", "a")])


SCENARIOS = (LANE, METER, ROSTER)
