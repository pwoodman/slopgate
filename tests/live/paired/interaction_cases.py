"""Additional public checks for stateful repairs. No grader inputs or solution code."""
from pathlib import Path
import sys
from textwrap import dedent

INSTALL = Path(__file__).resolve().parents[3] / "install"
sys.path.insert(0, str(INSTALL))
from behavior_cases import interaction_sequences


# Keep the adapter and subject inside the guest. The host computes paths from
# public operations only, grouping them by setup to bound failure trace size.
BUFFER = """
def make():
    return Ribbon(2)

initial = (2, False)

def observe(r):
    return r.status()

def apply(r, action):
    return r.seal() if action == "seal" else r.feed(action)

def model():
    accepted = []
    def transition(state, action):
        remaining, sealed = state
        if action == "seal":
            if remaining:
                return state, raised(ValueError, remaining)
            return (0, True), returned(tuple(accepted))
        if sealed:
            return state, raised(RuntimeError, "sealed")
        if remaining == 0:
            return state, raised(OverflowError, action)
        accepted.append(action)
        return (remaining - 1, False), returned(remaining - 1)
    return transition
"""

READINGS = """
make = Meter
initial = (0, 0)

def observe(m):
    return m.status()

def apply(m, action):
    return m.undo() if action == "undo" else m.record(action)

def model():
    states = []
    def transition(state, action):
        groups, total = state
        if action == "undo":
            if not states:
                return state, returned(None)
            old, value = states.pop()
            return old, returned(value)
        if action <= 0 or total + action > 6:
            return state, raised(ValueError, action)
        states.append((state, action))
        updated = (groups + 1, 0) if total or action == 6 else (groups, action)
        return updated, returned(updated)
    return transition
"""

CLAIMS = """
def make():
    desk = ClaimDesk()
    return desk, desk.register, desk.journal

initial = ({}, [])

def observe(subject):
    desk, register, journal = subject
    if desk.register is not register or desk.journal is not journal:
        raise AssertionError("Replaced a live collaborator")
    return {key: slip.value for key, slip in register.live.items()}, journal.rows

def apply(subject, action):
    desk, register, journal = subject
    if isinstance(action, tuple):
        register.issue(*action)
    else:
        return desk.claim(action)

def model():
    def transition(state, action):
        live, rows = state
        if isinstance(action, tuple):
            key, value = action
            live[key] = value
            return state, returned(None)
        if action not in live:
            return state, raised(KeyError, action)
        value = live.pop(action)
        rows.append((action, value))
        return state, returned((len(rows), value))
    return transition
"""

DISPATCH = """
make = Lane
initial = ()

def observe(lane):
    return lane.waiting()

def apply(lane, action):
    return lane.pull() if action == "pull" else lane.push(*action)

def model():
    ranks = {}
    def transition(state, action):
        if action == "pull":
            key = max(ranks, key=ranks.get) if ranks else None
            if key is not None:
                del ranks[key]
            return tuple(ranks), returned(key)
        key, priority = action
        if key in ranks:
            return state, raised(KeyError, key)
        ranks[key] = priority
        return tuple(ranks), returned(None)
    return transition
"""

RANKING = """
make = Board
initial = ()

def observe(board):
    return board.ranks()

def apply(board, action):
    return board.drop(action) if isinstance(action, str) else board.put(*action)

def model():
    scores = {}
    def transition(state, action):
        if isinstance(action, str):
            if action not in scores:
                return state, raised(KeyError, action)
            old = scores.pop(action)
        else:
            key, score = action
            old = scores.get(key)
            scores[key] = score
        return tuple(sorted(scores, key=scores.get, reverse=True)), returned(old)
    return transition
"""

SCHEMES = {
    "ribbon_sink": (BUFFER, ("seal", 8, -3), ((), (4,), (4, 1), (4, 1, "seal")), ("seal", 7)),
    "pair_meter": (READINGS, (0, 1, 5, 6, "undo"), ((), (6,), (2,), (3, 2)), ("undo", 2)),
    "claim_desk": (CLAIMS, ("x", "y", "missing"), ((), (("x", 4), ("y", 7)), (("x", 4), "x")),
                   ("x", ("x", -2), "x")),
    "dispatch_lane": (DISPATCH, ("pull", ("q", 4), ("c", 4), ("q", -1)),
                      ((), (("q", 1), ("b", 2))), ("pull", ("q", 4), "pull")),
    "roster": (RANKING, ("k", "d", ("d", 9), ("k", 9)),
               ((), (("k", -1), ("d", 9))), (("d", 9), ("k", 9))),
}


def augment(public, name):
    """Append methods to the fixture's last (Public) class before the WASI run."""
    adapter, actions, setups, tail = SCHEMES[name]
    paths = interaction_sequences(actions, prefixes=setups, recovery=tail)
    methods = []
    width = len(actions)**2
    for i in range(len(setups)):
        methods.append(f"    def test_sequence_{i}(self):\n"
                       f"        for path in paths[{i*width}:{(i+1)*width}]:\n"
                       "            check_sequence(self, make, initial, model(), apply, observe, path)\n")
    return (public.rstrip() + "\n" + "".join(methods) + "\n" +
            (INSTALL / "behavior_cases.py").read_text(encoding="utf8") +
            "\n" + dedent(adapter) + f"\npaths = {paths!r}\n")
