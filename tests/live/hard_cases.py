"""New repair tickets. Reference answers and fault variants stay outside the workspace."""

from cases import CASES, Case
from fresh import FRESH

RESERVE = Case(
    "In stock.py repair reserve(stock, lines) using the existing normalize helper. "
    "Each line is a (sku, positive integer) pair. Combine duplicate normalized SKUs. "
    "Reject unknown or insufficient stock with False and leave the entire stock mapping unchanged. "
    "Otherwise deduct in place and return True. Support one-shot line iterators, exact depletion "
    "and an empty order. Add tests for normalization, duplicate requests and rollback.",
    "stock",
    """from sku import normalize


def reserve(stock, lines):
    for sku, qty in lines:
        key = normalize(sku)
        if stock.get(key, 0) < qty:
            return False
        stock[key] -= qty
    return True
""",
    """from stock import reserve
items={'A':3}
assert reserve(items,[('a',1)]) is True
assert items=={'A':2}
""",
    """from stock import reserve
for qty in range(1,7):
    for left in range(1,9):
        items={'A':left,'B':2}
        lines=[(' b ',1),('a',qty),(' A ',1)]
        before=lines.copy()
        ok=left>=qty+1
        assert reserve(items,iter(lines)) is ok
        assert items==({'A':left-qty-1,'B':1} if ok else {'A':left,'B':2})
        assert lines==before
items={'A':1}
assert reserve(items,[('A',1),('c',1)]) is False and items=={'A':1}
assert reserve(items,[]) is True
""",
    """    for sku, qty in lines:
        key = normalize(sku)
        if stock.get(key, 0) < qty:
            return False
        stock[key] -= qty
    return True""",
    """    pending = {}
    for sku, qty in lines:
        key = normalize(sku)
        pending[key] = pending.get(key, 0) + qty
        if stock.get(key, 0) < pending[key]:
            return False
    for key, qty in pending.items():
        stock[key] -= qty
    return True""",
    (),
    """from stock import reserve
items={'X':2,'Y':1}
self.assertFalse(reserve(items,iter([(' y ',1),('x',1),(' X ',2)])))
self.assertEqual(items,{'X':2,'Y':1})
self.assertTrue(reserve(items,[(' x ',1),('X',1)]))
self.assertEqual(items,{'X':0,'Y':1})
""",
    (("sku.py", "def normalize(sku):\n    return sku.strip().upper()\n"),),
)

WINDOW = Case(
    "In ranges.py repair merge(ranges) for an unsorted one-shot iterable of pairs of integer "
    "endpoints. Return a list of sorted nonempty half-open tuples. Merge overlaps but keep "
    "touching intervals separate. Preserve nested intervals, reject reversed intervals with "
    "ValueError, discard zero-width intervals and never mutate the input. Add tests for these boundaries.",
    "ranges",
    """def merge(ranges):
    out = []
    for a,b in sorted(ranges):
        if out and a <= out[-1][1]:
            out[-1]=(out[-1][0],b)
        else:
            out.append((a,b))
    return out
""",
    """from ranges import merge
assert merge([(1,4),(2,5)])==[(1,5)]
assert merge([])==[]
""",
    """from ranges import merge
import itertools
for p in itertools.permutations([(0,10),(2,3),(9,12),(12,14),(7,7)]):
    assert merge(iter(p))==[(0,12),(12,14)]
v=[[1,3],[-2,0],[0,0],[1,3]]
saved=[x[:] for x in v]
assert merge(v)==[(-2,0),(1,3)] and v==saved
try:
    merge([(0,8),(3,2)])
except ValueError:
    pass
else:
    raise AssertionError("reversed")
""",
    """        if out and a <= out[-1][1]:
            out[-1]=(out[-1][0],b)""",
    """        if a > b:
            raise ValueError('reversed')
        if a == b:
            continue
        if out and a < out[-1][1]:
            out[-1]=(out[-1][0],max(b,out[-1][1]))""",
    (),
    """from ranges import merge
self.assertEqual(merge(iter([(7,8),(1,7),(3,4),(9,9)])),[(1,7),(7,8)])
with self.assertRaises(ValueError):
    merge([(3,1)])
""",
)


def variants(case, changes):
    from dataclasses import replace

    return replace(case, mutants=tuple(case.fix.replace(a, b) for a, b in changes))


HARD = {
    **CASES,
    **FRESH,
    "inventory": variants(
        RESERVE,
        [
            ("pending.get(key, 0) + qty", "qty"),
            ("< pending[key]", "<= pending[key]"),
            ("normalize(sku)", "sku"),
        ],
    ),
    "intervals": variants(
        WINDOW,
        [
            ("a < out", "a <= out"),
            ("max(b,out[-1][1])", "b"),
            ("if a == b:", "if False:"),
        ],
    ),
}
