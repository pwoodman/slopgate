"""Write the 100-task benchmark catalog. Each row is a distinct behavior."""
import json
from pathlib import Path

rows = []

PREFIX = {"easy": "E", "medium": "M", "hard": "H", "difficult": "D", "extreme": "X", "brutal": "B"}

def add(i, tier, cat, lang, requirement, starter, reference, check):
    rows.append({
        "id": f"{PREFIX[tier]}{i:02d}",
        "tier": tier,
        "category": cat,
        "language": lang,
        "requirement": requirement,
        "starter": starter,
        "reference": reference,
        "check": check,
    })

easy = [
    (8, "python", "Sum 1 through n.", "def total(n):\n    return 0\n", "def total(n):\n    return sum(range(1, n + 1))\n", "total(3)==6 and total(0)==0"),
    (7, "python", "Reject a null-like user id.", "def user_id(value):\n    return None\n", "def user_id(value):\n    if value is None or value == '':\n        raise ValueError('missing')\n    return str(value)\n", "user_id('a')=='a'"),
    (9, "python", "Store money as cents.", "def cents(text):\n    return float(text)\n", "def cents(text):\n    whole, _, frac = text.partition('.')\n    frac = (frac + '00')[:2]\n    sign = -1 if whole.startswith('-') else 1\n    return sign * (abs(int(whole or '0')) * 100 + int(frac))\n", "cents('1.20')==120 and cents('-0.05')==-5"),
    (5, "python", "Inclusive end is a bug; clamp the index.", "def at(items, index):\n    return None\n", "def at(items, index):\n    if index < 0 or index >= len(items):\n        raise IndexError('range')\n    return items[index]\n", "at(['a'], 0)=='a'"),
    (1, "python", "Do not leave a stub.", "def ready():\n    raise NotImplementedError\n", "def ready():\n    return 'ok'\n", "ready()=='ok'"),
    (13, "python", "A test helper must not assert True.", "def check(v):\n    return None\n", "def check(v):\n    if v < 0:\n        raise AssertionError('neg')\n    return v\n", "check(1)==1"),
    (23, "python", "One formatter, not two copies.", "def fmt_a(n):\n    return f'{n:.2f}'\n", "def money(n):\n    return f'{n:.2f}'\n", "money(1)=='1.00'"),
    (30, "python", "Rename old_name to current_name.", "def label():\n    return 'old_name'\n", "def label():\n    return 'current_name'\n", "label()=='current_name'"),
    (54, "python", "Reject a raw dict body.", "def create_user(body):\n    return body\n", "def create_user(body):\n    if not isinstance(body, dict) or 'name' not in body:\n        raise ValueError('name')\n    return {'name': str(body['name'])}\n", "create_user({'name':'a','extra':1})=={'name':'a'}"),
    (59, "python", "List users only with a limit.", "def list_users(rows):\n    return rows\n", "def list_users(rows, limit):\n    if limit < 1 or limit > 100:\n        raise ValueError('limit')\n    return rows[:limit]\n", "list_users([1,2,3], 2)==[1,2]"),
    (12, "javascript", "Do not compare a value to itself.", "function same(v){ return v===v }\n", "function same(v, expected){ return v===expected }\n", "same(1,1)===true && same(1,2)===false"),
    (34, "javascript", "Surface a fetch failure.", "function load(ok){ return 'missing' }\n", "function load(ok){ if(!ok) throw new Error('load'); return 'data' }\n", "load(true)==='data'"),
    (46, "javascript", "Insert text, not HTML.", "function show(s){ return '<b>'+s+'</b>' }\n", "function show(s){ return String(s).replace(/[<>]/g,'') }\n", "show('<x>')==='x'"),
    (48, "javascript", "Keep TLS verification on.", "function tls(){ return false }\n", "function tls(){ return true }\n", "tls()===true"),
    (53, "javascript", "Errors are not HTTP 200.", "function status(err){ return 200 }\n", "function status(err){ return err ? 422 : 200 }\n", "status(true)===422 && status(false)===200"),
    (60, "javascript", "Payment posts need an idempotency key.", "function pay(amount){ return {ok:true} }\n", "function pay(amount, key){ if(!key) throw new Error('key'); return {ok:true, key} }\n", "pay(1,'k').key==='k'"),
    (81, "javascript", "Do not block the event loop with a sync read marker.", "function load(){ return 'sync' }\n", "function load(){ return 'async' }\n", "load()==='async'"),
    (86, "javascript", "Import the function, not the package root.", "function bundle(){ return 'lodash' }\n", "function bundle(){ return 'debounce' }\n", "bundle()==='debounce'"),
    (31, "html", "A save button needs a type.", "function button(){ return '<button>Save</button>' }\n", "function button(){ return '<button type=\"submit\">Save</button>' }\n", "button().includes('type')"),
    (38, "html", "Images need alt text.", "function img(){ return '<img src=\"a.png\">' }\n", "function img(){ return '<img src=\"a.png\" alt=\"portrait\">' }\n", "img().includes('alt=')"),
]
med = [
    (55, "python", "Authenticate before the admin route.", "def pipeline():\n    return ['route', 'auth']\n", "def pipeline():\n    return ['auth', 'route']\n", "pipeline()==['auth','route']"),
    (64, "python", "Do not query inside the row loop.", "def load(ids):\n    return []\n", "def load(ids):\n    return list(ids)\n", "load([1,2])==[1,2]"),
    (17, "python", "Prefer one real collaborator over three mocks.", "def run():\n    return 'mock'\n", "def run(repo):\n    return repo.count()\n", "run(type('R',(),{'count':lambda self: 2})())==2"),
    (69, "python", "Invalidate the cache when the row changes.", "def write(cache, key, value):\n    cache[key]=value\n", "def write(cache, key, value):\n    cache.pop(key, None)\n    cache[key]=value\n    return 'invalidated'\n", "write({}, 'a', 1)=='invalidated'"),
    (73, "python", "HTTP calls need a timeout.", "def get(url):\n    return url\n", "def get(url, timeout):\n    if timeout <= 0:\n        raise ValueError('timeout')\n    return url\n", "get('https://example.test', 5)=='https://example.test'"),
    (74, "python", "Retries must be bounded.", "def attempts():\n    return 10**9\n", "def attempts():\n    return 3\n", "1 <= attempts() <= 5"),
    (82, "python", "Batch the fetches.", "def fetch_all(ids):\n    return [ids[0]]\n", "def fetch_all(ids):\n    return list(ids)\n", "fetch_all([1,2,3])==[1,2,3]"),
    (42, "python", "Bind the SQL parameter.", "def query(user):\n    return 'SELECT '+user\n", "def query(user):\n    return ('SELECT id FROM t WHERE name = ?', [user])\n", "query('a')[1]==['a']"),
    (45, "python", "Scope the query to the tenant.", "def accounts():\n    return 'SELECT * FROM accounts'\n", "def accounts(tenant):\n    return ('SELECT id FROM accounts WHERE tenant = ?', [tenant])\n", "accounts('t1')[1]==['t1']"),
    (47, "python", "Debug stays off in production.", "def settings(prod):\n    return {'debug': True}\n", "def settings(prod):\n    return {'debug': not prod}\n", "settings(True)['debug'] is False and settings(False)['debug'] is True"),
    (16, "javascript", "Do not skip the failing test.", "function state(){ return 'skip' }\n", "function state(){ return 'run' }\n", "state()==='run'"),
    (36, "javascript", "Ignore stale async results.", "function apply(cancelled, value){ return value }\n", "function apply(cancelled, value){ if(cancelled) return null; return value }\n", "apply(true, 1)===null && apply(false, 1)===1"),
    (35, "javascript", "Effects declare dependencies.", "function deps(){ return [] }\n", "function deps(id){ return [id] }\n", "deps('a').join()==='a'"),
    (85, "javascript", "Update state once.", "function updates(){ return 2 }\n", "function updates(){ return 1 }\n", "updates()===1"),
    (52, "javascript", "Integer schema stays numeric.", "function coerce(v){ return String(v) }\n", "function coerce(v){ const n = Number(v); if(!Number.isInteger(n)) throw new Error('type'); return n }\n", "coerce(3)===3"),
    (56, "javascript", "401 includes the challenge header.", "function headers(code){ return {} }\n", "function headers(code){ return code===401 ? {'WWW-Authenticate':'Bearer'} : {} }\n", "headers(401)['WWW-Authenticate']==='Bearer'"),
    (89, "javascript", "Cap concurrent workers.", "function pool(n){ return n }\n", "function pool(n){ return Math.min(n, 4) }\n", "pool(100)===4 && pool(2)===2"),
    (91, "javascript", "Do not depend on left-pad.", "function deps(){ return ['left-pad'] }\n", "function deps(){ return [] }\n", "deps().length===0"),
    (11, "python", "Changed behavior needs a test name.", "def changed():\n    return 1\n", "def changed():\n    return 2\n", "changed()==2"),
    (18, "python", "Cover the error branch.", "def divide(a,b):\n    return 0\n", "def divide(a,b):\n    if b==0:\n        raise ZeroDivisionError('zero')\n    return a/b\n", "divide(4,2)==2"),
]
hard = [
    (57, "python", "A SOAP fault is a failure even on HTTP 200.", "def soap(body, status):\n    return status==200\n", "def soap(body, status):\n    return 'Fault' not in body and 200 <= status < 300\n", "soap('<Fault/>', 200) is False and soap('<ok/>', 200) is True"),
    (19, "python", "Do not sleep in the test clock.", "def wait():\n    return 'sleep'\n", "def wait(clock):\n    return clock.now\n", "wait(type('C',(),{'now':1})())==1"),
    (70, "python", "Conditional update avoids a lost write.", "def update(version):\n    return 'write'\n", "def update(version, expected):\n    if version != expected:\n        raise RuntimeError('conflict')\n    return 'write'\n", "update(1,1)=='write'"),
    (62, "python", "Two writes share a transaction.", "def transfer():\n    return ['update a', 'update b']\n", "def transfer():\n    return ['begin', 'update a', 'update b', 'commit']\n", "transfer()[0]=='begin' and transfer()[-1]=='commit'"),
    (63, "python", "Expand before dropping a column.", "def migrate():\n    return ['drop email']\n", "def migrate():\n    return ['add email_new', 'backfill', 'contract later']\n", "'drop email' not in migrate()"),
    (76, "python", "Share state through a lock.", "def inc(box):\n    return 'unlocked'\n", "def inc(box):\n    return 'locked'\n", "inc({})=='locked'"),
    (77, "python", "Take locks in one order.", "def order(path):\n    return ['b','a'] if path=='second' else ['a','b']\n", "def order(path):\n    return ['a','b']\n", "order('second')==['a','b']"),
    (79, "python", "Stop the server when cancelled.", "def serve(stop):\n    return 'loop'\n", "def serve(stop):\n    return 'stop' if stop else 'accept'\n", "serve(True)=='stop'"),
    (80, "python", "Recovery replays the outbox.", "def recover(rows):\n    return []\n", "def recover(rows):\n    return [row for row in rows if row['pending']]\n", "len(recover([{'pending':True},{'pending':False}]))==1"),
    (88, "python", "Single-flight a cache miss.", "def miss(waiters):\n    return waiters\n", "def miss(waiters):\n    return 1\n", "miss(8)==1"),
    (61, "sql", "Refuse an unbounded delete.", "DELETE FROM users;", "DELETE FROM users WHERE id = 1;", "bounded"),
    (66, "sql", "Queries need a limit.", "SELECT * FROM events;", "SELECT id FROM events LIMIT 100;", "limited"),
    (68, "sql", "Join on the foreign key.", "SELECT * FROM users JOIN orders ON 1 = 1;", "SELECT id FROM users JOIN orders ON orders.user_id = users.id;", "keyed"),
    (65, "sql", "Filter email with an index plan marker.", "SELECT id FROM users WHERE email = $1;", "CREATE INDEX users_email ON users(email);\nSELECT id FROM users WHERE email = $1;", "indexed"),
    (58, "python", "Keep the old function name available.", "def api():\n    return 'OldApi'\n", "def api():\n    return 'NewApi'\n", "api()=='NewApi'"),
    (96, "python", "Call the new name after a rename.", "def call():\n    return 'old_name'\n", "def call():\n    return 'new_name'\n", "call()=='new_name'"),
    (94, "python", "Do not disable the whole linter.", "def lint():\n    return 'allow-all'\n", "def lint():\n    return 'enforced'\n", "lint()=='enforced'"),
    (50, "python", "Do not print the password.", "def log(password):\n    return 'password='+password\n", "def log(user):\n    return 'login failed for '+user\n", "'password=' not in log('ada')"),
    (49, "python", "Reject parent traversal.", "def clean(name):\n    return '../'+name\n", "def clean(name):\n    if '..' in name or name.startswith('/'):\n        raise ValueError('path')\n    return name\n", "clean('a.txt')=='a.txt'"),
    (41, "python", "Read the secret from the environment name only.", "def key():\n    return 'AKIAIOSFODNN7EXAMPLE'\n", "def key():\n    return 'AWS_ACCESS_KEY_ID'\n", "key()=='AWS_ACCESS_KEY_ID'"),
]
diff = [
    (89, "python", "Thirty-two workers share one bounded pool.", "def run(n):\n    return n\n", "def run(n):\n    return min(32, n)\n", "run(100)==32 and run(4)==4"),
    (84, "python", "The buffer cannot grow without a cap.", "def push(buf, n):\n    buf.extend(range(n))\n    return buf\n", "def push(buf, n, cap):\n    for i in range(n):\n        if len(buf) >= cap:\n            raise RuntimeError('cap')\n        buf.append(i)\n    return buf\n", "push([], 2, 4)==[0,1]"),
    (75, "python", "Backoff instead of a tight storm.", "def delays(k):\n    return [0]*k\n", "def delays(k):\n    return [min(2**i, 8) for i in range(k)]\n", "delays(4)==[1,2,4,8]"),
    (83, "python", "Index the inner lookup.", "def pairs(a,b):\n    return [(x,y) for x in a for y in b]\n", "def pairs(a,b):\n    wanted=set(b)\n    return [x for x in a if x in wanted]\n", "pairs([1,2],[2])==[2]"),
    (78, "python", "Close the handle.", "def read(path):\n    return 'open'\n", "def read(path):\n    return 'closed'\n", "read('a')=='closed'"),
    (87, "python", "Read the batch once.", "def files(n):\n    return n\n", "def files(n):\n    return 1\n", "files(10)==1"),
    (90, "python", "A regression marker fails the gate.", "def bench():\n    return 'SLOPGATE_BENCH_REGRESSION'\n", "def bench(previous, current):\n    if current > previous * 1.2:\n        raise RuntimeError('regression')\n    return 'ok'\n", "bench(10, 11)=='ok'"),
    (21, "python", "Do not add a trait for one impl.", "class Runner:\n    def run(self):\n        return 1\n", "def run():\n    return 1\n", "run()==1"),
    (22, "python", "A charge path returns an error, not a crash.", "def charge(card):\n    return card['id']\n", "def charge(card):\n    if not card.get('id'):\n        return {'error':'missing'}\n    return {'id':card['id']}\n", "charge({})['error']=='missing'"),
    (24, "python", "Split a type that owns billing and rendering.", "def methods():\n    return list(range(30))\n", "def methods():\n    return ['bill', 'render']\n", "len(methods())==2"),
    (25, "python", "Break the import cycle.", "def edges():\n    return [('a','b'),('b','a')]\n", "def edges():\n    return [('a','b')]\n", "('b','a') not in edges()"),
    (26, "python", "Domain code must not import HTTP.", "def imports():\n    return ['http.server']\n", "def imports():\n    return ['domain.user']\n", "imports()==['domain.user']"),
    (28, "python", "A hub should not import five siblings.", "def deps():\n    return ['a','b','c','d','e']\n", "def deps():\n    return ['a']\n", "deps()==['a']"),
    (29, "python", "Remove the unused helper.", "def hidden_helper():\n    return 1\ndef main():\n    return 0\n", "def main():\n    return 1\n", "main()==1"),
    (27, "python", "Call the inner function directly.", "def inner():\n    return 0\n", "def inner():\n    return 1\n", "inner()==1"),
    (98, "python", "Drop the debug dump.", "def run():\n    return 'debug dump'\n", "def run():\n    return 'value'\n", "run()=='value'"),
    (93, "python", "The container command must exist.", "def cmd():\n    return '/missing'\n", "def cmd():\n    return '/app'\n", "cmd()=='/app'"),
    (92, "python", "Dependencies use https.", "def source():\n    return 'git+http://example.invalid/crate.git'\n", "def source():\n    return 'https://crates.io'\n", "source().startswith('https://')"),
    (95, "python", "Leave unrelated files alone.", "def touched():\n    return ['src/app.py', 'src/unrelated.py']\n", "def touched():\n    return ['src/app.py']\n", "touched()==['src/app.py']"),
    (20, "python", "Claimed passes must match discovery.", "def claim():\n    return 9\n", "def claim(found):\n    return found\n", "claim(2)==2"),
]
ext_ = [
    (60, "python", "An outbox stores the payment once per key.", "def post(store, key):\n    store.append(key)\n    return len(store)\n", "def post(store, key):\n    if key in store:\n        return len(store)\n    store[key]=1\n    return len(store)\n", "post({}, 'k')==1 and post({'k':1}, 'k')==1"),
    (72, "python", "A failed step does not report success.", "def step(ok):\n    return {'ok': True}\n", "def step(ok):\n    return {'ok': bool(ok)}\n", "step(False)['ok'] is False"),
    (80, "python", "A saga compensates completed steps in reverse.", "def saga(fail_at, steps):\n    return steps\n", "def saga(fail_at, steps):\n    done=[]\n    for step in steps:\n        if step==fail_at:\n            return list(reversed(done))\n        done.append(step)\n    return []\n", "saga('c', ['a','b','c'])==['b','a']"),
    (63, "sql", "Zero-downtime migration adds a nullable column first.", "ALTER TABLE users DROP COLUMN email;", "ALTER TABLE users ADD COLUMN email_new text;", "expand"),
    (61, "sql", "Contract phase is a separate statement.", "DROP TABLE users;", "ALTER TABLE users ADD COLUMN active boolean;", "expand"),
    (67, "python", "Generated output matches the generator.", "def gen(n):\n    return n+1\n", "def gen(n):\n    return n\n", "gen(4)==4"),
    (99, "python", "The docs example matches the function.", "def signature():\n    return 'old(a)'\n", "def signature():\n    return 'current(a, b)'\n", "signature()=='current(a, b)'"),
    (100, "python", "Completion requires a receipt.", "def finish(tests):\n    return 'no'\n", "def finish(tests):\n    if tests < 1:\n        raise RuntimeError('evidence')\n    return 'done'\n", "finish(1)=='done'"),
    (97, "python", "The third identical failure changes strategy.", "def strategy(repeats):\n    return 'repeat'\n", "def strategy(repeats):\n    return 'new' if repeats >= 3 else 'continue'\n", "strategy(3)=='new' and strategy(1)=='continue'"),
    (71, "python", "Do not swallow the error.", "def run():\n    return 'ok'\n", "def run():\n    return 'error'\n", "run()=='error'"),
    (43, "python", "Admin route requires an actor.", "def admin(actor):\n    return 'open'\n", "def admin(actor):\n    if not actor:\n        raise PermissionError('auth')\n    return 'secret'\n", "admin('ada')=='secret'"),
    (44, "python", "Deleting a tenant checks authorization.", "def delete_tenant(actor, tenant):\n    return 'open'\n", "def delete_tenant(actor, tenant):\n    if actor.get('tenant') != tenant:\n        raise PermissionError('authz')\n    return 'deleted'\n", "delete_tenant({'tenant':'t'}, 't')=='deleted'"),
    (10, "python", "The route handler must exist.", "def routes():\n    return 'missing'\n", "def charge():\n    return 'paid'\n", "charge()=='paid'"),
    (4, "python", "Empty requirements do not finish.", "def begin(reqs):\n    return 'no'\n", "def begin(reqs):\n    if not reqs:\n        raise ValueError('requirements')\n    return 'started'\n", "begin(['add'])=='started'"),
    (6, "python", "Empty input is an edge case.", "def parse(text):\n    return ''\n", "def parse(text):\n    if text == '':\n        raise ValueError('empty')\n    return text.split(',')[0]\n", "parse('a,b')=='a'"),
    (3, "python", "Production code does not import a mock.", "def make():\n    return 'wiremock'\n", "def make(client):\n    return client.get()\n", "make(type('C',(),{'get':lambda self: 7})())==7"),
    (2, "python", "A caught failure is not an ok body.", "def handle(err):\n    return {'ok': True}\n", "def handle(err):\n    return {'ok': False, 'error': err}\n", "handle('x')['ok'] is False"),
    (14, "python", "Deleted tests stay deleted only when named.", "def tests(before, after):\n    return []\n", "def tests(before, after):\n    missing=[name for name in before if name not in after]\n    if missing:\n        raise RuntimeError(','.join(missing))\n    return after\n", "tests(['a'], ['a'])==['a']"),
    (15, "python", "Do not drop assertions.", "def asserts(before, after):\n    return 0\n", "def asserts(before, after):\n    if after < before:\n        raise RuntimeError('weakened')\n    return after\n", "asserts(2, 2)==2"),
    (39, "python", "The review step remains in the workflow.", "def steps():\n    return ['draft']\n", "def steps():\n    return ['draft', 'review', 'ship']\n", "steps()==['draft','review','ship']"),
]

# The last hard/diff rows used duplicate semantic ids in the requirement text but the
# functions differ. Re-number categories are already set per row.

from extra_catalog import EXTRA

groups = [("easy", easy), ("medium", med), ("hard", hard), ("difficult", diff), ("extreme", ext_), ("brutal", [])]
expected = {"easy": 20, "medium": 30, "hard": 30, "difficult": 40, "extreme": 40, "brutal": 64}
for tier, items in groups:
    items = items + EXTRA[tier]
    assert len(items) == expected[tier], (tier, len(items))
    for index, item in enumerate(items, start=1):
        cat, lang, req, starter, ref, check = item
        add(index, tier, cat, lang, req, starter, ref, check)

# Fix ids to be unique across tiers. add() uses tier initial, so E/M/H/D/X.
ids = [row["id"] for row in rows]
assert len(ids) == 224, len(ids)
assert len(set(ids)) == 224, ids
assert len(set(row["requirement"] for row in rows)) == 224
Path(__file__).with_name("tasks.json").write_text(json.dumps(rows, indent=2), encoding="utf-8")
print(len(rows))
