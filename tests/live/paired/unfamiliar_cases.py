"""Fresh, small public APIs. Only the grader builds the randomized checks."""
from dataclasses import dataclass
from random import Random
from textwrap import dedent, indent


@dataclass(frozen=True)
class Case:
    name: str
    query: str
    spec: str
    source: str
    public: str
    reference: str
    checks: tuple

    def reserved(self, seed):
        rng = Random(f"{self.name}-{seed}")
        header = self.public.split("class Public(")[0]
        methods = []
        for i in range(12):
            n = rng.randrange(2, 12)
            tag = rng.choice(["", "mix Ed", "0", "x/y", "tag"]) + str(rng.randrange(10000))
            data = [rng.randint(-100, 100) for _ in range(n)]
            setup = f"n, tag, data = {n}, {tag!r}, {data!r}\n"
            code = setup + dedent(self.checks[i % len(self.checks)]).strip()
            methods.append(f"    def test_{i:02d}(self):\n" + indent(code, "        "))
        return header + "class Reserved(unittest.TestCase):\n" + "\n".join(methods) + "\n"


def case(name, query, spec, source, public, fixes, *checks):
    source = dedent(source).strip() + "\n"
    reference = source
    for old, new in fixes:
        if reference.count(old) != 1:
            raise ValueError(old)
        reference = reference.replace(old, new)
    return Case(name, query, " ".join(spec.split()), source, dedent(public).lstrip(), reference, checks)


TILES = case("tile_wire", "TilePort",
    """TilePort.read(raw) takes a mapping with a string name and optional cells, a list of
    [x,y] integer pairs. Return a Tile containing Cell instances in input order, including
    duplicates. Missing or null cells means empty. TilePort.write(tile) returns a mapping
    with name and cells as fresh lists of lists. No input or output may share mutable data
    with the Tile. Tile.shift(dx) adds dx to every cell's x in place and returns None.""",
    """
    class Cell:
        def __init__(self, x, y):
            self.x, self.y = x, y

    class Tile:
        def __init__(self, name, cells):
            self.name, self.cells = name, cells

        def shift(self, dx):
            for cell in self.cells:
                cell[0] += dx

    class TilePort:
        def read(self, raw):
            return Tile(raw["name"], raw["cells"])

        def write(self, tile):
            return {"name": tile.name, "cells": tile.cells}
    """,
    """
    import unittest
    from tile_wire import Cell, Tile, TilePort
    class Public(unittest.TestCase):
        def test_read(self):
            t = TilePort().read({"name":"A","cells":[[2,1]]})
            self.assertIsInstance(t.cells[0], Cell)
        def test_write(self):
            t = Tile("B", [Cell(5, 3)])
            self.assertEqual(TilePort().write(t)["cells"], [[5,3]])
        def test_empty(self):
            self.assertEqual(TilePort().read({"name":"Z","cells":[]}).cells, [])
    """,
    [('cell[0] += dx', 'cell.x += dx'),
     ('raw["cells"]', '[Cell(*xy) for xy in (raw.get("cells") or [])]'),
     ('"cells": tile.cells', '"cells": [[p.x,p.y] for p in tile.cells]')],
    """
    p = TilePort()
    raw = dict(name=tag, cells=[[v,n] for v in data]+[[data[0],n]])
    t = p.read(raw)
    self.assertIsInstance(t, Tile)
    self.assertTrue(all(isinstance(c, Cell) for c in t.cells))
    self.assertEqual(p.write(t), raw)
    """,
    """
    p = TilePort()
    for raw in (dict(name=tag), dict(name=tag, cells=None)):
        self.assertEqual(p.write(p.read(raw)), dict(name=tag,cells=[]))
    """,
    """
    p = TilePort()
    raw = dict(name=tag, cells=[[n,data[0]]])
    t = p.read(raw)
    raw["cells"][0][0] = 0
    self.assertIsNone(t.shift(-2*n))
    self.assertEqual(t.cells[0].x, -n)
    self.assertEqual(raw["cells"][0][0],0)
    """,
    """
    p = TilePort()
    t = Tile(tag, [Cell(n, v) for v in data])
    saved = p.write(t)
    saved["cells"][0][1] += n
    saved["cells"].clear()
    self.assertEqual(p.write(t), dict(name=tag, cells=[[n,v] for v in data]))
    """)


PACKET = case("ribbon_sink", "Ribbon",
    """Ribbon(n) holds exactly n integer samples, n positive. feed(value) returns the remaining
    capacity. Reaching capacity does not finalize it. Extra input before sealing raises
    OverflowError(value). seal() raises ValueError(remaining) until full, then returns an
    immutable tuple in arrival order. Repeated seal returns the same result. Once sealed,
    feed always raises RuntimeError('sealed'). Every rejected call preserves all state.
    status() returns (remaining, sealed_bool).""",
    """
    class Ribbon:
        def __init__(self, n):
            self.limit = n
            self.samples = []
            self.sealed = False

        def feed(self, value):
            self.samples.append(value)
            if len(self.samples) > self.limit:
                raise OverflowError(value)
            self.sealed = len(self.samples) == self.limit
            return self.limit - len(self.samples)

        def seal(self):
            self.sealed = True
            return self.samples

        def status(self):
            return (self.limit - len(self.samples), self.sealed)
    """,
    """
    import unittest
    from ribbon_sink import Ribbon
    class Public(unittest.TestCase):
        def test_last(self):
            r = Ribbon(1)
            self.assertEqual(r.feed(7), 0)
            self.assertEqual(r.status(), (0, False))
        def test_finish(self):
            r = Ribbon(1)
            r.feed(9)
            self.assertEqual(r.seal(), (9,))
        def test_initial(self):
            self.assertEqual(Ribbon(2).status(), (2,False))
    """,
    [('self.samples.append(value)\n        if len(self.samples) > self.limit:',
      'if self.sealed:\n            raise RuntimeError("sealed")\n        if len(self.samples) >= self.limit:'),
     ('self.sealed = len(self.samples) == self.limit', 'self.samples.append(value)'),
     ('self.sealed = True\n        return self.samples',
      'if self.status()[0]:\n            raise ValueError(self.status()[0])\n        self.sealed = True\n        return tuple(self.samples)')],
    """
    r = Ribbon(n)
    for i, value in enumerate(data):
        with self.assertRaises(ValueError) as cm: r.seal()
        self.assertEqual(cm.exception.args,(n-i,))
        self.assertEqual(r.status(),(n-i,False))
        self.assertEqual(r.feed(value),n-i-1)
    self.assertEqual(r.seal(),tuple(data))
    """,
    """
    r = Ribbon(n)
    for v in data: r.feed(v)
    for v in data[::-1]:
        with self.assertRaises(OverflowError) as cm: r.feed(v)
        self.assertEqual(cm.exception.args,(v,))
        self.assertEqual(r.status(),(0,False))
    self.assertEqual(r.seal(),tuple(data))
    """,
    """
    r = Ribbon(n)
    for v in data: r.feed(v)
    self.assertEqual(r.seal(),tuple(data))
    for v in data:
        with self.assertRaises(RuntimeError) as cm: r.feed(v)
        self.assertEqual(cm.exception.args,('sealed',))
        self.assertEqual(r.status(),(0,True))
        self.assertEqual(r.seal(),tuple(data))
    """)


DESK = case("claim_desk", "ClaimDesk",
    """ClaimDesk uses a Register and a Journal. Register.take(key) removes and returns a stored
    Slip, raising KeyError(key) if absent. Journal.add(slip) appends a (key, value) tuple and
    returns its 1-based position. ClaimDesk.claim(key) transfers one slip from the register
    to the journal and returns (position, value). Missing claims have no effect. The same key
    can be issued again after a claim. Existing register and journal objects must stay live.""",
    """
    class Slip:
        def __init__(self, key, value):
            self.key, self.value = key, value

    class Register:
        def __init__(self):
            self.live = {}

        def issue(self, key, value):
            self.live[key] = Slip(key, value)

        def take(self, key):
            return self.live[key].value

    class Journal:
        def __init__(self):
            self.rows = []

        def add(self, slip):
            self.rows.append(slip)
            return len(self.rows) - 1

    class ClaimDesk:
        def __init__(self):
            self.register = Register()
            self.journal = Journal()

        def claim(self, key):
            value = self.register.take(key)
            return self.journal.add(value)
    """,
    """
    import unittest
    from claim_desk import ClaimDesk, Journal, Register, Slip
    class Public(unittest.TestCase):
        def test_claim(self):
            desk = ClaimDesk()
            desk.register.issue("k", 5)
            self.assertEqual(desk.claim("k"), (1,5))
        def test_row(self):
            desk = ClaimDesk()
            desk.register.issue("k", 5)
            desk.claim("k")
            self.assertEqual(desk.journal.rows, [("k",5)])
        def test_missing(self):
            with self.assertRaises(KeyError): ClaimDesk().claim("missing")
    """,
    [('return self.live[key].value','return self.live.pop(key)'),
     ('self.rows.append(slip)','self.rows.append((slip.key, slip.value))'),
     ('len(self.rows) - 1','len(self.rows)'),
     ('return self.journal.add(value)','return self.journal.add(value), value.value')],
    """
    r = Register()
    r.issue(tag, data)
    saved = r.live[tag]
    self.assertIs(r.take(tag),saved)
    self.assertNotIn(tag,r.live)
    with self.assertRaises(KeyError) as cm: r.take(tag)
    self.assertEqual(cm.exception.args,(tag,))
    """,
    """
    j = Journal()
    for i,v in enumerate(data):
        self.assertEqual(j.add(Slip(tag,v)),i+1)
    self.assertEqual(j.rows,[(tag,v) for v in data])
    """,
    """
    d = ClaimDesk()
    reg, log = d.register, d.journal
    for i,v in enumerate(data):
        reg.issue(tag,v)
        self.assertEqual(d.claim(tag),(i+1,v))
        with self.assertRaises(KeyError) as cm: d.claim(tag)
        self.assertEqual(cm.exception.args,(tag,))
        self.assertEqual(log.rows,[(tag,x) for x in data[:i+1]])
    self.assertIs(d.register,reg)
    self.assertIs(d.journal,log)
    """,
    """
    d = ClaimDesk()
    for i,v in enumerate(data): d.register.issue(str(i),v)
    for i,v in enumerate(reversed(data)):
        key = str(n-i-1)
        self.assertEqual(d.claim(key),(i+1,v))
        self.assertEqual(len(d.register.live),n-i-1)
    self.assertEqual(d.journal.rows,[(str(n-i-1),v) for i,v in enumerate(reversed(data))])
    """)


CASES = (TILES, PACKET, DESK)
