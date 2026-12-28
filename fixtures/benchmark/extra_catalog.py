"""Additional benchmark tasks. Each row is a different behavior."""

def go(fn, sig, ret, starter, ref, check, req, cat=70):
    def wrap(body):
        return f"package main\nfunc {fn}({sig}) {ret} {{\n    {body}\n}}\n"
    return (cat, "go", req, wrap(starter), wrap(ref), check)

def rs(fn, sig, ret, starter, ref, check, req, cat=70):
    def wrap(body):
        return f"fn {fn}({sig}) -> {ret} {{\n    {body}\n}}\n"
    return (cat, "rust", req, wrap(starter), wrap(ref), check)

def java(fn, sig, ret, starter, ref, check, req, cat=70):
    def wrap(body):
        return f"class Solution {{\n    static {ret} {fn}({sig}) {{\n        {body}\n    }}\n}}\n"
    return (cat, "java", req, wrap(starter), wrap(ref), check)

def cs(fn, sig, ret, starter, ref, check, req, cat=70):
    def wrap(body):
        return f"static class Solution {{\n    public static {ret} {fn}({sig}) {{\n        {body}\n    }}\n}}\n"
    return (cat, "csharp", req, wrap(starter), wrap(ref), check)

def sql(starter, ref, check, req, cat=61):
    return (cat, "sql", req, starter, ref, check)

MEDIUM = [
    go("cap4", "n int", "int", "return n", "if n > 4 {\n        return 4\n    }\n    return n", "cap4(9) == 4 && cap4(1) == 1", "Cap a Go pool at four workers.", 89),
    go("blank", "name string", "int", "return 1", "if name == \"\" {\n        return 0\n    }\n    return 1", "blank(\"\") == 0 && blank(\"ada\") == 1", "Reject a blank Go name before insert.", 7),
    go("keep", "old int, incoming int", "int", "return incoming", "if old != 0 {\n        return old\n    }\n    return incoming", "keep(3, 9) == 3 && keep(0, 9) == 9", "A Go merge keeps a stored value.", 69),
    rs("floor0", "n: i32", "i32", "return n;", "if n < 0 { 0 } else { n }", "floor0(-3) == 0 && floor0(2) == 2", "Rust money floors at zero.", 9),
    rs("pair", "a: i32, b: i32", "i32", "return a;", "return a + b;", "pair(2, 3) == 5", "Rust adds the two window samples.", 83),
    rs("even", "n: i32", "i32", "return 0;", "if n % 2 == 0 { 1 } else { 0 }", "even(4) == 1 && even(3) == 0", "Rust marks only even invoice ids.", 5),
    java("gap", "int a, int b", "int", "return a - b;", "int d = a - b; return d < 0 ? -d : d;", "Solution.gap(2, 5) == 3", "Java reports the absolute gap.", 8),
    java("title", "String s", "int", "return 1;", "if (s == null || s.isEmpty()) return 0; return s.length();", "Solution.title(\"\") == 0 && Solution.title(\"ab\") == 2", "Java rejects an empty title.", 7),
    cs("Lower", "int a, int b", "int", "return a;", "return a < b ? a : b;", "Solution.Lower(4, 2) == 2", "C# picks the lower of two bids.", 9),
    cs("Ready", "int n", "int", "return 0;", "return n > 0 ? 1 : 0;", "Solution.Ready(3) == 1 && Solution.Ready(0) == 0", "C# is ready only when the count is positive.", 1),
]

HARD = [
    go("fee", "cents int", "int", "return cents", "if cents < 100 {\n        return cents + 30\n    }\n    return cents", "fee(50) == 80 && fee(100) == 100", "Go adds a thirty-cent fee under one dollar.", 9),
    go("page", "offset int, limit int", "int", "return offset", "if limit > 20 {\n        limit = 20\n    }\n    return offset + limit", "page(10, 100) == 30 && page(0, 5) == 5", "Go pages never advance more than twenty.", 59),
    rs("slot", "holds: i32, want: i32", "i32", "return want;", "if holds + want > 8 { holds } else { holds + want }", "slot(6, 4) == 6 && slot(1, 2) == 3", "Rust refuses a reservation past eight seats.", 89),
    rs("mask", "n: i32", "i32", "return n;", "return n & 7;", "mask(15) == 7 && mask(3) == 3", "Rust keeps the low three permission bits.", 41),
    java("tax", "int cents", "int", "return cents;", "return cents - (cents / 10);", "Solution.tax(100) == 90", "Java withholds a tenth, rounded down.", 9),
    java("code", "int status", "int", "return 200;", "if (status >= 400) return status; return 200;", "Solution.code(404) == 404 && Solution.code(201) == 200", "Java preserves client error statuses.", 53),
    cs("Band", "int n", "int", "return 1;", "if (n < 10) return 1; if (n < 50) return 2; return 3;", "Solution.Band(9) == 1 && Solution.Band(20) == 2 && Solution.Band(80) == 3", "C# assigns three shipping bands.", 8),
    cs("Token", "int has", "int", "return 1;", "return has == 1 ? 1 : 0;", "Solution.Token(0) == 0 && Solution.Token(1) == 1", "C# accepts only a present bearer flag.", 43),
    sql("UPDATE accounts SET active = 0;", "UPDATE accounts SET active = 0 WHERE id = 4;", "bounded", "A Go-free SQL update names the account id.", 62),
    sql("SELECT id FROM audit;", "SELECT id FROM audit LIMIT 25;", "limited", "Audit reads stop at twenty-five rows.", 66),
]

DIFFICULT = [
    go("tries", "n int", "int", "return n", "if n < 1 {\n        return 1\n    }\n    if n > 3 {\n        return 3\n    }\n    return n", "tries(0) == 1 && tries(9) == 3 && tries(2) == 2", "Go retries stay between one and three.", 74),
    go("order", "second int", "string", "return \"b\"", "return \"a\"", "order(1) == \"a\"", "Go always locks the ledger before the cache.", 77),
    go("flight", "waiters int", "int", "return waiters", "return 1", "flight(8) == 1", "Go single-flights a stampede down to one fetch.", 88),
    go("dedupe", "seen int", "int", "return seen + 1", "if seen == 1 {\n        return 1\n    }\n    return 1", "dedupe(1) == 1 && dedupe(0) == 1", "Go stores an outbox key only once.", 60),
    go("shift", "n int", "int", "return 0", "step := 1\n    for i := 0; i < n; i++ {\n        step *= 2\n        if step > 8 {\n            step = 8\n        }\n    }\n    return step", "shift(1) == 2 && shift(4) == 8", "Go backoff doubles and then sticks at eight.", 75),
    go("batch", "n int", "int", "return n", "return 1", "batch(12) == 1", "Go reads a directory listing once.", 87),
    rs("quota", "used: i32, add: i32", "i32", "return used + add;", "if used + add > 100 { used } else { used + add }", "quota(90, 20) == 90 && quota(10, 5) == 15", "Rust stops a quota at one hundred.", 84),
    rs("idx", "n: i32", "i32", "return n;", "if n < 0 || n >= 4 { -1 } else { n }", "idx(-1) == -1 && idx(4) == -1 && idx(2) == 2", "Rust returns minus one outside a four-slot buffer.", 5),
    rs("close", "open: i32", "i32", "return open;", "return 0;", "close(1) == 0", "Rust closes the handle before return.", 78),
    rs("reg", "prev: i32, cur: i32", "i32", "return 1;", "if cur > prev + prev / 5 { 0 } else { 1 }", "reg(10, 13) == 0 && reg(10, 11) == 1", "Rust fails when the sample grows by more than a fifth.", 90),
    rs("deps", "n: i32", "i32", "return n;", "return 1;", "deps(5) == 1", "Rust keeps a single sibling import.", 28),
    rs("layer", "http: i32", "i32", "return http;", "return 0;", "layer(1) == 0", "Rust domain code drops the HTTP import.", 26),
    java("pool", "int n", "int", "return n;", "return Math.min(n, 32);", "Solution.pool(100) == 32 && Solution.pool(3) == 3", "Java shares one pool of thirty-two.", 89),
    java("saga", "String fail", "String", "return fail;", "if (\"c\".equals(fail)) return \"b\"; return \"none\";", "Solution.saga(\"c\").equals(\"b\") && Solution.saga(\"a\").equals(\"none\")", "Java compensates the step before the failed one.", 80),
    java("lease", "int held", "int", "return held + 1;", "if (held >= 2) return held; return held + 1;", "Solution.lease(2) == 2 && Solution.lease(0) == 1", "Java grants at most two leases.", 76),
    java("origin", "String raw", "int", "return 0;", "return raw.startsWith(\"https://\") ? 1 : 0;", "Solution.origin(\"https://crates.io\") == 1 && Solution.origin(\"http://bad\") == 0", "Java accepts only an https origin.", 92),
    java("claim", "int found", "int", "return 9;", "return found;", "Solution.claim(2) == 2", "Java reports the discovered test count.", 20),
    cs("Span", "int start, int len", "int", "return start + len + 1;", "if (len < 0) return start; return start + len;", "Solution.Span(3, -1) == 3 && Solution.Span(3, 2) == 5", "C# refuses a negative span.", 8),
    cs("Gate", "int previous, int current", "int", "return 1;", "if (current > previous * 2) return 0; return 1;", "Solution.Gate(4, 9) == 0 && Solution.Gate(4, 6) == 1", "C# rejects a sample that more than doubles.", 90),
    cs("Hub", "int count", "int", "return count;", "return count > 1 ? 1 : count;", "Solution.Hub(5) == 1", "C# collapses a hub to one dependency.", 28),
]

EXTREME = [
    go("pay", "seen int, key int", "int", "return seen + 1", "if seen == key {\n        return seen\n    }\n    return key", "pay(7, 7) == 7 && pay(0, 7) == 7", "Go records a payment key once.", 60),
    go("step", "ok int", "int", "return 1", "return ok", "step(0) == 0 && step(1) == 1", "Go does not report success after a failed step.", 72),
    go("comp", "done int", "int", "return done", "if done == 0 {\n        return 0\n    }\n    return done - 1", "comp(3) == 2 && comp(0) == 0", "Go compensates one completed saga step.", 80),
    go("strategy", "repeats int", "int", "return 0", "if repeats >= 3 {\n        return 1\n    }\n    return 0", "strategy(3) == 1 && strategy(1) == 0", "Go changes strategy on the third identical failure.", 97),
    go("actor", "present int", "int", "return 1", "if present == 0 {\n        return 0\n    }\n    return 1", "actor(0) == 0 && actor(1) == 1", "Go admin actions require an actor.", 43),
    go("tenant", "actor int, target int", "int", "return 1", "if actor != target {\n        return 0\n    }\n    return 1", "tenant(2, 2) == 1 && tenant(2, 3) == 0", "Go deletes a tenant only for its owner.", 44),
    rs("outbox", "seen: i32, key: i32", "i32", "return seen + 1;", "if seen == key { seen } else { key }", "outbox(4, 4) == 4 && outbox(0, 4) == 4", "Rust keeps one outbox entry per key.", 60),
    rs("fail", "ok: i32", "i32", "return 1;", "return ok;", "fail(0) == 0", "Rust returns the failure bit unchanged.", 72),
    rs("back", "done: i32", "i32", "return done;", "if done == 0 { 0 } else { done - 1 }", "back(4) == 3 && back(0) == 0", "Rust walks the saga compensation backward one step.", 80),
    rs("third", "repeats: i32", "i32", "return 0;", "if repeats >= 3 { 1 } else { 0 }", "third(3) == 1 && third(2) == 0", "Rust demands a new strategy at three repeats.", 97),
    rs("allow", "actor: i32", "i32", "return 1;", "if actor == 0 { 0 } else { 1 }", "allow(0) == 0 && allow(2) == 1", "Rust hides the admin result without an actor.", 43),
    rs("owner", "actor: i32, target: i32", "i32", "return 1;", "if actor == target { 1 } else { 0 }", "owner(5, 5) == 1 && owner(5, 6) == 0", "Rust authorizes a tenant delete by owner id.", 44),
    java("once", "int seen, int key", "int", "return seen + 1;", "if (seen == key) return seen; return key;", "Solution.once(8, 8) == 8 && Solution.once(0, 8) == 8", "Java posts an idempotent payment once.", 60),
    java("okbit", "int ok", "int", "return 1;", "return ok;", "Solution.okbit(0) == 0", "Java does not flip a failed step to success.", 72),
    java("undo", "int done", "int", "return done;", "if (done == 0) return 0; return done - 1;", "Solution.undo(5) == 4", "Java undoes the latest completed saga step.", 80),
    java("plan", "int repeats", "int", "return 0;", "return repeats >= 3 ? 1 : 0;", "Solution.plan(3) == 1 && Solution.plan(1) == 0", "Java switches plan after three identical faults.", 97),
    java("who", "int actor", "int", "return 1;", "return actor == 0 ? 0 : 1;", "Solution.who(0) == 0 && Solution.who(9) == 1", "Java checks the actor before the admin body.", 43),
    cs("Once", "int seen, int key", "int", "return seen + 1;", "if (seen == key) return seen; return key;", "Solution.Once(6, 6) == 6 && Solution.Once(0, 6) == 6", "C# charges an idempotency key a single time.", 60),
    cs("Bit", "int ok", "int", "return 1;", "return ok;", "Solution.Bit(0) == 0", "C# keeps a failed bit failed.", 72),
    cs("Undo", "int done", "int", "return done;", "if (done == 0) return 0; return done - 1;", "Solution.Undo(2) == 1 && Solution.Undo(0) == 0", "C# compensates one finished workflow step.", 80),
]

BRUTAL = [
    go("migrate", "phase int", "int", "return 3", "if phase == 0 {\n        return 1\n    }\n    if phase == 1 {\n        return 2\n    }\n    return 0", "migrate(0) == 1 && migrate(1) == 2 && migrate(2) == 0", "Go migration adds, backfills, then stops before drop.", 63),
    go("locks", "path int", "string", "if path == 2 {\n        return \"b,a\"\n    }\n    return \"a,b\"", "return \"a,b\"", "locks(2) == \"a,b\" && locks(1) == \"a,b\"", "Go uses one lock order on every path.", 77),
    go("replay", "pending int, sent int", "int", "return sent", "return pending", "replay(4, 1) == 4", "Go replays the pending outbox, not the sent rows.", 80),
    go("budget", "used int, cost int, cap int", "int", "return 1", "if used+cost > cap {\n        return 0\n    }\n    return 1", "budget(8, 5, 10) == 0 && budget(1, 2, 10) == 1", "Go rejects work that would pass the budget.", 84),
    go("split", "parts int", "int", "return parts", "if parts > 2 {\n        return 2\n    }\n    return parts", "split(6) == 2 && split(1) == 1", "Go splits a type down to two responsibilities.", 24),
    go("cycle", "back int", "int", "return back", "return 0", "cycle(1) == 0", "Go drops the edge that closes the cycle.", 25),
    go("receipt", "tests int", "int", "return 1", "if tests < 1 {\n        return 0\n    }\n    return 1", "receipt(0) == 0 && receipt(2) == 1", "Go refuses completion without a test receipt.", 100),
    go("empty", "n int", "int", "return 1", "if n == 0 {\n        return 0\n    }\n    return 1", "empty(0) == 0 && empty(2) == 1", "Go treats an empty batch as its own edge.", 6),
    rs("phase", "phase: i32", "i32", "return 3;", "if phase == 0 { 1 } else if phase == 1 { 2 } else { 0 }", "phase(0) == 1 && phase(1) == 2 && phase(2) == 0", "Rust expands a column before any contract step.", 63),
    rs("rank", "path: i32", "i32", "return path;", "return 1;", "rank(2) == 1 && rank(1) == 1", "Rust ranks the ledger lock ahead of the cache.", 77),
    rs("pend", "pending: i32, sent: i32", "i32", "return sent;", "return pending;", "pend(5, 0) == 5", "Rust replays pending rows and ignores sent ones.", 80),
    rs("cost", "used: i32, add: i32, cap: i32", "i32", "return 1;", "if used + add > cap { 0 } else { 1 }", "cost(7, 4, 10) == 0 && cost(1, 1, 10) == 1", "Rust blocks a cost that crosses the cap.", 84),
    rs("roles", "n: i32", "i32", "return n;", "if n > 2 { 2 } else { n }", "roles(9) == 2", "Rust keeps billing and render as two roles.", 24),
    rs("edge", "back: i32", "i32", "return back;", "return 0;", "edge(1) == 0", "Rust removes the return edge of a cycle.", 25),
    rs("done", "tests: i32", "i32", "return 1;", "if tests < 1 { 0 } else { 1 }", "done(0) == 0 && done(1) == 1", "Rust finishes only when a receipt exists.", 100),
    rs("zero", "n: i32", "i32", "return 1;", "if n == 0 { 0 } else { 1 }", "zero(0) == 0 && zero(3) == 1", "Rust handles a zero-length input as empty.", 6),
    java("phase", "int phase", "int", "return 3;", "if (phase == 0) return 1; if (phase == 1) return 2; return 0;", "Solution.phase(0) == 1 && Solution.phase(1) == 2 && Solution.phase(2) == 0", "Java adds a nullable column before backfill.", 63),
    java("rank", "int path", "int", "return path;", "return 1;", "Solution.rank(2) == 1", "Java takes the account lock before the session lock.", 77),
    java("pend", "int pending, int sent", "int", "return sent;", "return pending;", "Solution.pend(6, 1) == 6", "Java replays every pending event.", 80),
    java("cost", "int used, int add, int cap", "int", "return 1;", "return used + add > cap ? 0 : 1;", "Solution.cost(9, 3, 10) == 0 && Solution.cost(2, 2, 10) == 1", "Java rejects the write when the budget is short.", 84),
    java("roles", "int n", "int", "return n;", "return Math.min(n, 2);", "Solution.roles(7) == 2 && Solution.roles(1) == 1", "Java leaves two methods on an overgrown type.", 24),
    java("edge", "int back", "int", "return back;", "return 0;", "Solution.edge(1) == 0", "Java breaks a two-node import cycle.", 25),
    java("done", "int tests", "int", "return 1;", "return tests < 1 ? 0 : 1;", "Solution.done(0) == 0 && Solution.done(4) == 1", "Java completion checks the receipt count.", 100),
    java("zero", "int n", "int", "return 1;", "return n == 0 ? 0 : 1;", "Solution.zero(0) == 0 && Solution.zero(8) == 1", "Java treats zero items as the empty edge.", 6),
    java("mock", "int flag", "int", "return flag;", "return 0;", "Solution.mock(1) == 0", "Java production code drops the mock flag.", 3),
    java("body", "int failed", "int", "return 1;", "return failed == 1 ? 0 : 1;", "Solution.body(1) == 0 && Solution.body(0) == 1", "Java does not answer a failure with an ok body.", 2),
    cs("Phase", "int phase", "int", "return 3;", "if (phase == 0) return 1; if (phase == 1) return 2; return 0;", "Solution.Phase(0) == 1 && Solution.Phase(1) == 2 && Solution.Phase(2) == 0", "C# expands, backfills, and refuses an early drop.", 63),
    cs("Rank", "int path", "int", "return path;", "return 1;", "Solution.Rank(2) == 1 && Solution.Rank(1) == 1", "C# locks invoices before notifications.", 77),
    cs("Pend", "int pending, int sent", "int", "return sent;", "return pending;", "Solution.Pend(3, 9) == 3", "C# replays the pending queue only.", 80),
    cs("Cost", "int used, int add, int cap", "int", "return 1;", "return used + add > cap ? 0 : 1;", "Solution.Cost(5, 6, 10) == 0 && Solution.Cost(5, 5, 10) == 1", "C# stops when used plus add exceeds the cap.", 84),
    cs("Roles", "int n", "int", "return n;", "return n > 2 ? 2 : n;", "Solution.Roles(12) == 2", "C# cuts an oversized type back to two roles.", 24),
    cs("Edge", "int back", "int", "return back;", "return 0;", "Solution.Edge(1) == 0", "C# deletes the backward cycle edge.", 25),
    cs("Done", "int tests", "int", "return 1;", "return tests < 1 ? 0 : 1;", "Solution.Done(0) == 0 && Solution.Done(1) == 1", "C# will not finish on an empty receipt.", 100),
    cs("Zero", "int n", "int", "return 1;", "return n == 0 ? 0 : 1;", "Solution.Zero(0) == 0 && Solution.Zero(1) == 1", "C# flags a zero batch as empty.", 6),
    cs("Mock", "int flag", "int", "return flag;", "return 0;", "Solution.Mock(1) == 0", "C# strips the production mock flag.", 3),
    cs("Body", "int failed", "int", "return 1;", "return failed == 1 ? 0 : 1;", "Solution.Body(1) == 0", "C# returns a failure body when the call failed.", 2),
    sql("DELETE FROM sessions;", "DELETE FROM sessions WHERE id = 9;", "bounded", "Session deletes name the session id.", 61),
    sql("SELECT id FROM users JOIN grants ON 1 = 1;", "SELECT id FROM users JOIN grants ON grants.user_id = users.id;", "keyed", "Grants join through user_id.", 68),
    sql("SELECT id FROM invoices;", "CREATE INDEX invoices_id ON invoices(id);\nSELECT id FROM invoices WHERE id = 1;", "indexed", "Invoice lookup is marked with an index.", 65),
    sql("ALTER TABLE invoices DROP COLUMN note;", "ALTER TABLE invoices ADD COLUMN note_new text;", "expand", "Invoice notes grow by an added column.", 63),
    go("ledger", "open int, debit int, credit int", "int", "return open", "bal := open\n    if debit > bal {\n        return bal\n    }\n    bal = bal - debit + credit\n    if bal > 500 {\n        return 500\n    }\n    return bal", "ledger(100, 40, 10) == 70 && ledger(10, 80, 0) == 10 && ledger(400, 0, 200) == 500", "Go refuses an overdraft and caps a ledger at five hundred.", 9),
    go("reserve", "stock int, ask int", "int", "return stock - ask", "if ask > stock {\n        return stock\n    }\n    left := stock - ask\n    if left < 2 {\n        return stock\n    }\n    return left", "reserve(10, 7) == 3 && reserve(4, 3) == 4 && reserve(4, 9) == 4", "Go keeps two units on the shelf or reserves nothing.", 89),
    go("cooldown", "left int, ticks int", "int", "return left", "if ticks >= left {\n        return 0\n    }\n    return left - ticks", "cooldown(5, 2) == 3 && cooldown(2, 9) == 0", "Go counts a cooldown down to zero and stops.", 75),
    go("fare", "miles int, minutes int", "int", "return miles", "total := 3 + miles*2 + minutes\n    if total > 40 {\n        return 40\n    }\n    return total", "fare(4, 5) == 16 && fare(30, 10) == 40", "Go prices a ride as a flag drop plus miles and minutes, capped at forty.", 9),
    go("seat", "taken int, want int", "int", "return taken + want", "if taken+want > 8 {\n        return taken\n    }\n    if want < 1 {\n        return taken\n    }\n    return taken + want", "seat(6, 3) == 6 && seat(1, 2) == 3 && seat(1, 0) == 1", "Go seats a party only when the table has room and the party is non-zero.", 89),
    go("streak", "days int, missed int", "int", "return days", "if missed > 0 {\n        return 0\n    }\n    if days > 7 {\n        return 7\n    }\n    return days", "streak(3, 1) == 0 && streak(9, 0) == 7 && streak(4, 0) == 4", "Go resets a streak after a miss and stops counting at seven.", 8),
    rs("tank", "level: i32, add: i32", "i32", "return level + add;", "let next = level + add; if next > 80 { 80 } else if next < 0 { 0 } else { next }", "tank(70, 20) == 80 && tank(10, -30) == 0 && tank(10, 5) == 15", "Rust fills a tank without passing eighty or dropping below zero.", 84),
    rs("queue", "waiting: i32, served: i32", "i32", "return waiting;", "if served >= waiting { 0 } else { waiting - served }", "queue(8, 3) == 5 && queue(2, 9) == 0", "Rust removes served tickets and never goes negative.", 88),
    rs("slot", "start: i32, minutes: i32", "i32", "return start;", "if minutes > 90 { start } else if minutes < 15 { start } else { start + minutes }", "slot(600, 120) == 600 && slot(600, 10) == 600 && slot(600, 30) == 630", "Rust books a slot only for a meeting between fifteen and ninety minutes.", 76),
    rs("curve", "raw: i32", "i32", "return raw;", "if raw < 40 { 40 } else if raw > 95 { 95 } else { raw }", "curve(20) == 40 && curve(99) == 95 && curve(70) == 70", "Rust curves a score into the forties through ninety-five.", 90),
    rs("delay", "minutes: i32", "i32", "return 0;", "if minutes < 30 { 0 } else if minutes < 120 { 10 } else { 25 }", "delay(10) == 0 && delay(45) == 10 && delay(180) == 25", "Rust credits ten after thirty minutes and twenty-five after two hours.", 9),
    rs("parcel", "grams: i32", "i32", "return 1;", "if grams <= 500 { 1 } else if grams <= 2000 { 2 } else { 3 }", "parcel(400) == 1 && parcel(1500) == 2 && parcel(3000) == 3", "Rust sorts a parcel into three weight classes.", 8),
    java("pick", "int stock, int ask", "int", "return stock - ask;", "if (ask > stock) return stock; int left = stock - ask; if (left < 2) return stock; return left;", "Solution.pick(10, 7) == 3 && Solution.pick(4, 3) == 4", "Java leaves two units in a bin or picks nothing.", 89),
    java("meter", "int miles, int minutes", "int", "return miles;", "int total = 3 + miles * 2 + minutes; return total > 40 ? 40 : total;", "Solution.meter(4, 5) == 16 && Solution.meter(30, 10) == 40", "Java meters a fare with a flag drop and a forty cap.", 9),
    java("span", "int start, int minutes", "int", "return start;", "if (minutes > 90 || minutes < 15) return start; return start + minutes;", "Solution.span(600, 120) == 600 && Solution.span(600, 30) == 630", "Java accepts a booking only inside fifteen to ninety minutes.", 76),
    java("credit", "int minutes", "int", "return 0;", "if (minutes < 30) return 0; if (minutes < 120) return 10; return 25;", "Solution.credit(10) == 0 && Solution.credit(45) == 10 && Solution.credit(180) == 25", "Java pays a delay credit on two thresholds.", 9),
    java("classOf", "int grams", "int", "return 1;", "if (grams <= 500) return 1; if (grams <= 2000) return 2; return 3;", "Solution.classOf(400) == 1 && Solution.classOf(1500) == 2 && Solution.classOf(3000) == 3", "Java classifies a parcel by three weight breaks.", 8),
    java("hold", "int open, int debit, int credit", "int", "return open;", "if (debit > open) return open; int bal = open - debit + credit; return bal > 500 ? 500 : bal;", "Solution.hold(100, 40, 10) == 70 && Solution.hold(10, 80, 0) == 10 && Solution.hold(400, 0, 200) == 500", "Java blocks an overdraft and caps the held balance at five hundred.", 9),
    cs("Watt", "int used, int add", "int", "return used + add;", "int next = used + add; if (next > 80) return 80; if (next < 0) return 0; return next;", "Solution.Watt(70, 20) == 80 && Solution.Watt(10, -30) == 0 && Solution.Watt(10, 5) == 15", "C# keeps a watt reading inside zero through eighty.", 84),
    cs("Served", "int waiting, int served", "int", "return waiting;", "if (served >= waiting) return 0; return waiting - served;", "Solution.Served(8, 3) == 5 && Solution.Served(2, 9) == 0", "C# drops served callers from the queue without going negative.", 88),
    cs("Curve", "int raw", "int", "return raw;", "if (raw < 40) return 40; if (raw > 95) return 95; return raw;", "Solution.Curve(20) == 40 && Solution.Curve(99) == 95 && Solution.Curve(70) == 70", "C# curves a mark into the forties through ninety-five.", 90),
    cs("Miss", "int days, int missed", "int", "return days;", "if (missed > 0) return 0; if (days > 7) return 7; return days;", "Solution.Miss(3, 1) == 0 && Solution.Miss(9, 0) == 7 && Solution.Miss(4, 0) == 4", "C# clears a streak on a miss and stops at seven days.", 8),
    cs("Shelf", "int stock, int ask", "int", "return stock - ask;", "if (ask > stock) return stock; int left = stock - ask; if (left < 2) return stock; return left;", "Solution.Shelf(10, 7) == 3 && Solution.Shelf(4, 3) == 4", "C# will not leave a shelf with fewer than two units.", 89),
    cs("Ride", "int miles, int minutes", "int", "return miles;", "int total = 3 + miles * 2 + minutes; return total > 40 ? 40 : total;", "Solution.Ride(4, 5) == 16 && Solution.Ride(30, 10) == 40", "C# adds a flag drop to miles and minutes and caps the ride at forty.", 9),
]

EXTRA = {
    "easy": [],
    "medium": MEDIUM,
    "hard": HARD,
    "difficult": DIFFICULT,
    "extreme": EXTREME,
    "brutal": BRUTAL,
}
