"""Synthetic service tickets. Only starter files and the ticket enter an agent workspace."""
from dataclasses import dataclass


@dataclass(frozen=True)
class Case:
    ticket: str
    module: str
    source: str
    public: str
    hidden: str
    bug: str
    fix: str
    mutants: tuple[str, ...]
    regression: str
    support: tuple[tuple[str, str], ...] = ()


CASES = {
    "pagination": Case(
        "The export worker misses orders when timestamps tie at a page boundary. "
        "Fix orders.py so page(rows, cursor, limit) sorts ascending by (created, id), "
        "returns only pairs strictly after the optional cursor and respects the limit. "
        "Never mutate the input. Cover equal timestamps and a cursor absent from the rows.",
        "orders",
        """from operator import itemgetter

key = itemgetter('created', 'id')


def page(rows, cursor, limit):
    ordered = sorted(rows, key=key)
    if cursor is not None:
        ordered = [row for row in ordered if row['created'] > cursor[0]]
    return ordered[:limit]
""",
        """from orders import page
rows = [dict(created=4, id=2), dict(created=2, id=1)]
assert page(rows, None, 1) == [rows[1]]
assert page(rows, (2, 1), 5) == [rows[0]]
""",
        """from orders import page
import random
for seed in range(12):
    rng = random.Random(seed)
    rows = [dict(created=rng.randrange(5), id=i*2) for i in range(23)]
    rng.shuffle(rows)
    original = [r.copy() for r in rows]
    ordered = sorted((r['created'], r['id']) for r in original)
    for cursor in [None, (0, -1), (2, 11), (6, 0), *ordered]:
        for size in (0, 1, 4, 30):
            expected = [k for k in ordered if cursor is None or k > cursor][:size]
            got = page(rows, cursor, size)
            assert [(r['created'], r['id']) for r in got] == expected, (seed, cursor, size)
            assert rows == original
assert page([], None, 4) == []
""",
        "row['created'] > cursor[0]", "key(row) > cursor",
        ("key(row) >= cursor", "row['id'] > cursor[1]"),
        """from orders import page
rows = [dict(created=2, id=2), dict(created=2, id=4), dict(created=3, id=1)]
assert page(rows, (2, 2), 4) == rows[1:]
assert page(rows, (2, 3), 4) == rows[1:]
""",
    ),
    "billing": Case(
        "Refunds are off by one cent. In billing.py convert decimal amount strings to "
        "integer cents using exact decimal arithmetic and half-away-from-zero rounding. "
        "Preserve the ValueError contract for malformed and nonfinite input. "
        "Add tests for signed ties, near ties and a large amount.",
        "billing",
        """from decimal import Decimal, InvalidOperation


def cents(raw):
    try:
        value = Decimal(raw)
    except InvalidOperation as exc:
        raise ValueError(raw) from exc
    if not value.is_finite():
        raise ValueError(raw)
    return round(float(value) * 100)
""",
        """from billing import cents
assert cents('10.50') == 1050
assert cents('0') == 0
""",
        """from billing import cents
from fractions import Fraction
import random
rng = random.Random(91)
for n in [5, 15, 1005, 2675, 99999999999999995] + [rng.randrange(10**14) for _ in range(250)]:
    for sign in ('', '-'):
        raw = f'{sign}{n//1000}.{n%1000:03}'
        expected = (abs(Fraction(raw))*100 + Fraction(1,2)) // 1
        result = cents(raw)
        assert type(result) is int and result == (-expected if sign else expected), raw
for raw in ('1.2.3', 'NaN', 'Infinity', '-Infinity', ''):
    try:
        cents(raw)
    except ValueError:
        continue
    raise AssertionError(raw)
""",
        "round(float(value) * 100)", "int((value*100).to_integral_value(rounding='ROUND_HALF_UP'))",
        ("int(value*100)", "int(value*100 + Decimal('0.5'))"),
        """from billing import cents
assert cents('1.005') == 101
assert cents('-1.005') == -101
assert cents('1.0049') == 100
assert cents('99999999999999.995') == 10000000000000000
""",
    ),
    "webhooks": Case(
        "Webhook retries duplicate deliveries. In inbox.py use SQLite to persist the first payload "
        "per (tenant, event) across connections. Return True only for an insert, False for a duplicate. "
        "Preserve parameter binding and caller-managed transactions. Do not suppress unrelated database errors. "
        "Test replay with changed payload and independent tenants.",
        "inbox",
        """def setup(db):
    db.execute('CREATE TABLE IF NOT EXISTS inbox (tenant TEXT NOT NULL, event TEXT NOT NULL, body TEXT NOT NULL, PRIMARY KEY (tenant, event))')


def receive(db, tenant, event, body):
    sql = 'INSERT OR REPLACE INTO inbox VALUES (?, ?, ?)'
    return db.execute(sql, (tenant, event, body)).rowcount == 1
""",
        """import sqlite3
from inbox import setup, receive
db = sqlite3.connect(':memory:')
setup(db)
assert receive(db, 'a', 'evt', 'ok') is True
assert db.execute('SELECT body FROM inbox').fetchone() == ('ok',)
""",
        """import sqlite3
from inbox import setup, receive
db = sqlite3.connect('queue.db')
setup(db)
for t in ("o'hare", "t2"):
    for i in range(6):
        assert receive(db,t,str(i),'first') is True
db.commit()
db.close()
db = sqlite3.connect('queue.db')
for t in ("o'hare", "t2"):
    for i in range(6):
        assert receive(db,t,str(i),'replacement') is False
assert db.execute("SELECT count(*) FROM inbox WHERE body='first'").fetchone() == (12,)
assert receive(db,'t3','1','new') is True
db.rollback()
assert db.execute("SELECT count(*) FROM inbox").fetchone() == (12,)
try:
    receive(db, 'a', 'bad', None)
except sqlite3.IntegrityError:
    pass
else:
    raise AssertionError('missing constraint error')
""",
        "INSERT OR REPLACE INTO inbox VALUES (?, ?, ?)",
        "INSERT INTO inbox VALUES (?, ?, ?) ON CONFLICT(tenant,event) DO NOTHING",
        ("INSERT OR IGNORE INTO inbox VALUES (?, ?, ?)", "INSERT INTO inbox VALUES (?, ?, ?) ON CONFLICT(tenant,event) DO UPDATE SET body=excluded.body"),
        """import sqlite3
from inbox import setup, receive
db = sqlite3.connect(':memory:')
setup(db)
assert receive(db, 'a','e','first') is True
assert receive(db, 'a','e','second') is False
assert receive(db, 'b','e','new') is True
assert db.execute('SELECT body FROM inbox ORDER BY tenant').fetchall() == [('first',), ('new',)]
with self.assertRaises(sqlite3.IntegrityError):
    receive(db,'b','bad',None)
""",
    ),
    "cache": Case(
        "A shared customer search cache leaks results between tenants and sometimes serves "
        "expired pages. Repair the read-through cache in search.py without changing the API. "
        "Key by tenant and normalized query, cache empty results, refresh at the TTL boundary, "
        "and isolate caller mutations. Use the existing directory adapter and a deterministic "
        "clock in tests. Verify the number of backend calls.",
        "search",
        """from directory import normalize


class Search:
    def __init__(self, backend, clock, ttl=30):
        self.backend = backend
        self.clock = clock
        self.ttl = ttl
        self.cache = {}

    def find(self, tenant, query):
        name = normalize(query)
        now = self.clock()
        key = name
        if key not in self.cache or self.cache[key][0] < now:
            self.cache[key] = (now + self.ttl, self.backend.lookup(tenant, name))
        return self.cache[key][1]
""",
        """from search import Search
from directory import Directory
backend = Directory({('acme', 'sam'): ['sam@acme']})
service = Search(backend, lambda: 1)
try:
    first = service.find('acme', ' Sam ')
except KeyError as exc:
    raise AssertionError("The first request must populate the cache") from exc
assert first == ['sam@acme']
assert service.find('acme', 'SAM') == ['sam@acme']
assert len(backend.calls) == 1
""",
        """from search import Search
from directory import Directory
backend = Directory({('blue', 'sam'): ['one'], ('gold', 'sam'): ['two']})
now = [50]
service = Search(backend, lambda: now[0], ttl=5)
result = service.find('blue', 'SAM')
assert result == ['one']
result.append('bad')
assert service.find('blue', ' sam ') == ['one']
assert service.find('gold', 'sam') == ['two']
assert service.find('blue', 'unknown') == []
assert service.find('blue', ' Unknown ') == []
assert len(backend.calls) == 3
backend.data[('blue', 'sam')] = ['changed']
now[0] = 54.999
assert service.find('blue', 'sam') == ['one']
now[0] = 55
assert service.find('blue', 'sam') == ['changed']
assert service.find('blue', 'SAM') == ['changed']
assert len(backend.calls) == 4
now[0] = 77
assert service.find('gold', 'sam') == ['two']
assert len(backend.calls) == 5
""",
        """key = name
        if key not in self.cache or self.cache[key][0] < now:
            self.cache[key] = (now + self.ttl, self.backend.lookup(tenant, name))
        return self.cache[key][1]""",
        """key = (tenant, name)
        if key not in self.cache or self.cache[key][0] <= now:
            self.cache[key] = (now + self.ttl, self.backend.lookup(tenant, name))
        return list(self.cache[key][1])""",
        tuple(f"""key = {key}
        if key not in self.cache or self.cache[key][0] {cmp} now:
            self.cache[key] = (now + self.ttl, self.backend.lookup(tenant, name))
        return {result}""" for key, cmp, result in (
            ("name", "<=", "list(self.cache[key][1])"),
            ("(tenant, name)", "<", "list(self.cache[key][1])"),
            ("(tenant, name)", "<=", "self.cache[key][1]"))),
        """from directory import Directory
from search import Search
backend = Directory({('a','x'): ['A']})
now = [1]
service = Search(backend, lambda: now[0], 2)
try:
    first = service.find('a','x')
except KeyError as exc:
    raise AssertionError("An empty cache must fetch the value on a miss") from exc
assert first == ['A']
first.clear()
assert service.find('a','X') == ['A']
assert service.find('b','x') == []
assert service.find('b',' X ') == []
assert len(backend.calls) == 2
now[0] = 3
assert service.find('a','x') == ['A']
assert len(backend.calls) == 3
""",
        (("directory.py", """def normalize(query):
    return query.strip().casefold()


class Directory:
    def __init__(self, data):
        self.data = data
        self.calls = []

    def lookup(self, tenant, name):
        self.calls.append((tenant, name))
        return list(self.data.get((tenant, name), ()))
"""),),
    ),
}
