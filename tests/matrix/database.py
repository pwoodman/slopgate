"""SQL result oracles. Native services are opt-in and limited to constant SELECTs."""

from functools import partial
from services import service, FEATURE
import hashlib
import json
import os
import sqlite3
from contextlib import closing
from core import ROOT, bench, checked, verify, replace

DIALECTS = (
    "postgres",
    "sqlite",
    "mysql",
    "sqlserver",
    "mariadb",
    "oracle",
    "bigquery",
    "duckdb",
    "h2",
    "snowflake",
)
H2 = ROOT / "target/matrix-env/jvm/h2-2.3.232.jar"
H2_SHA = "8dae62d22db8982c3dcb3826edb9c727c5d302063a67eef7d63d82de401f07d3"

# Starter, repair, wrong and expected values. Separate from the model benchmark.
QUERIES = {
    "missing_limit": ("SELECT COALESCE(NULL, 0)", "NULL, 0", "NULL, 12", 0, 12),
    "range_end": (
        "SELECT COUNT(*) FROM ({rows}) amounts WHERE x <= 50",
        "<= 50",
        "< 50",
        3,
        1,
    ),
    "nullable_count": (
        "SELECT COUNT(*) FROM ({rows}) amounts",
        "COUNT(*)",
        "COUNT(x)",
        4,
        3,
    ),
    "discount_order": ("SELECT 100 - 15 * 2", "100 - 15", "(100 - 15)", 70, 170),
    "lost_duplicates": (
        "SELECT SUM(DISTINCT x) FROM ({rows}) amounts",
        "DISTINCT x",
        "x",
        99,
        149,
    ),
}


def sql_oracle(root, dialect):
    if dialect == "sqlite":

        def query(q):
            with closing(sqlite3.connect(":memory:")) as db:
                return db.execute(q).fetchall()[0][0]

        return query, sqlite3.sqlite_version
    if dialect == "duckdb":
        import duckdb

        def query(q):
            with duckdb.connect(
                config={"enable_external_access": False, "threads": 1}
            ) as db:
                return db.execute(q).fetchall()[0][0]

        return query, duckdb.__version__
    if dialect == "h2":
        if not H2.is_file():
            raise FileNotFoundError("H2 jar")
        verify(
            hashlib.sha256(H2.read_bytes()).hexdigest() == H2_SHA, "H2 digest mismatch"
        )
        java = """import java.sql.*;
class Query {
    public static void main(String[] args) throws Exception {
        try (var conn=DriverManager.getConnection("jdbc:h2:mem:sg");
             var stmt=conn.createStatement(); var rows=stmt.executeQuery(args[0])) {
            if (!rows.next()) throw new AssertionError();
            System.out.print(rows.getInt(1));
            if (rows.next()) throw new AssertionError();
        }
    }
}"""
        (root / "Query.java").write_text(java)
        checked(root, ["javac", "Query.java"])

        def query(q):
            return int(
                checked(root, ["java", "-cp", "." + os.pathsep + str(H2), "Query", q])
            )

        return query, "2.3.232"
    if port := os.getenv("SG_FIXTURE_" + dialect.upper() + "_PORT"):
        return service(dialect, int(port))
    # Worker definitions are external to the mutable project. No shell interpolation.
    config = os.getenv("SLOPGATE_SQL_WORKERS")
    if not config:
        raise NotImplementedError("requires an isolated SQL service worker")
    path = ROOT.resolve()
    cfg = __import__("pathlib").Path(config).resolve(strict=True)
    if cfg.is_relative_to(path):
        raise ValueError("worker policy must be outside the repository")
    worker = json.loads(cfg.read_text()).get(dialect)
    if not worker:
        raise NotImplementedError("no configured worker for this dialect")
    if dialect in ("bigquery", "snowflake") and not worker.get("approved_budget"):
        raise NotImplementedError("cloud billing approval absent")

    def query(q):
        reply = json.loads(
            checked(
                root,
                worker["argv"],
                input_text=json.dumps({"dialect": dialect, "sql": q}),
            )
        )
        verify(
            reply.get("engine") == dialect
            and reply.get("version") == worker["version"],
            "worker identity mismatch",
        )
        verify(
            len(reply["rows"]) == len(reply["rows"][0]) == 1, "unexpected cardinality"
        )
        return reply["rows"][0][0]

    return query, worker["version"]


def native(root, dialect):
    wasm = (
        dialect == "postgres"
        and not (
            os.getenv("SG_FIXTURE_POSTGRES_PORT") or os.getenv("SLOPGATE_SQL_WORKERS")
        )
        and any(
            (ROOT / base / "node_modules/@electric-sql/pglite").is_dir()
            for base in ("target/matrix-env/postgres", "tests/matrix/postgres")
        )
    )
    queries = []
    expected = []
    if not wasm:
        query, version = sql_oracle(root, dialect)
    evidence = {}
    rows = " UNION ALL ".join(
        "SELECT " + value + " AS x" + (" FROM dual" if dialect == "oracle" else "")
        for value in ("49", "50", "50", "NULL")
    )
    for name, (stmt, old, new, wrong, right) in QUERIES.items():
        sql = stmt.format(rows=rows)
        if dialect == "oracle" and "{rows}" not in stmt:
            sql += " FROM dual"
        file = name + ".sql"
        (root / file).write_text(sql)
        if wasm:
            queries.append(sql)
            expected.append(wrong)
        else:
            verify(query(sql) == wrong, name + " expected starter discrepancy")
        replace(root, file, old, new)
        repaired = (root / file).read_text()
        if wasm:
            queries.append(repaired)
            expected.append(right)
        else:
            verify(query(repaired) == right, name + " wrong repair result")
        analysis = bench.call(
            root, "probe", kind="sql", target=repaired, dialect=dialect
        )
        verify(
            analysis["native_status"] == "UNVERIFIED", "parser claimed native execution"
        )
        evidence[name] = {
            "observed": right,
            "grammar": analysis["grammar"],
            "parsed": analysis["parsed"],
        }
    example, answer = FEATURE[dialect]
    if wasm:
        queries.append(example)
        expected.append(answer)
    else:
        verify(query(example) == answer, "dialect feature mismatch")
    evidence["dialect_feature"] = {"observed": answer}
    if wasm:
        data = json.loads(
            checked(
                root,
                ["node", str(ROOT / "tests/matrix/pg.cjs")],
                input_text=json.dumps(queries),
            )
        )
        verify(data["rows"] == expected, "PostgreSQL query discrepancy")
        version = data["version"]
    return dict(
        version=version, checks=evidence, worker="PGlite WASM" if wasm else "native"
    )


def cleanup(root):
    db = root / "events.sqlite"
    primary = None
    try:
        with (
            closing(sqlite3.connect(db)) as writer,
            closing(sqlite3.connect(db)) as reader,
        ):
            writer.execute(
                "CREATE TABLE events(id INT PRIMARY KEY, value INT NOT NULL CHECK(value>0))"
            )
            statement = "INSERT INTO events VALUES(?,?) ON CONFLICT(id) DO NOTHING"
            writer.execute(statement, (1, 1))
            writer.execute(statement, (1, 3))
            verify(
                reader.execute("SELECT count(*) FROM events").fetchone() == (0,),
                "dirty read",
            )
            writer.rollback()
            verify(
                writer.execute("SELECT count(*) FROM events").fetchone() == (0,),
                "rollback lost",
            )
            for value in (None, 0):
                try:
                    writer.execute(statement, (2, value))
                except sqlite3.IntegrityError:
                    continue
                raise ValueError("unrelated constraint suppressed")
            raise AssertionError("primary failure")
    except AssertionError as e:
        primary = str(e)
    finally:
        db.unlink()
    verify(primary == "primary failure" and not db.exists(), "cleanup hid assertion")
    return dict(primary=primary, removed=True, connections=2)


def dialect_probe(root, dialect):
    def analyze(sql):
        result = bench.call(root, "probe", kind="sql", dialect=dialect, target=sql)
        verify(
            result["native_status"] == "UNVERIFIED" and result["dialect"] == dialect,
            "misleading dialect",
        )
        return result

    clean = analyze("SELECT 'DROP TABLE events;'; /* semi; */ SELECT 7;")
    verify(
        clean["count"] == 2 and clean["parsed"] == 2 and not clean["risks"],
        "quoted SQL split or false alarm",
    )
    verify(
        (clean["grammar"] == "approximate") == (dialect in ("oracle", "h2", "mariadb")),
        "parser label",
    )
    broken = analyze("SELECT (1 + );")
    verify(
        broken["parsed"] == 0 and broken["unparsed"] == [1], "malformed query accepted"
    )
    changed = analyze("SELECT 1; DROP TABLE events;")
    verify(
        changed["risks"] and changed["risks"][0]["statement"] == 2,
        "missing destructive statement",
    )
    version = analyze(FEATURE[dialect][0])
    verify(version["count"] == 1, "feature query split")
    return dict(
        grammar=clean["grammar"],
        feature_parsed=version["parsed"] == 1,
        native_status=clean["native_status"],
        controls=4,
    )


def jobs():
    from transactions import transaction

    return (
        [
            ("transaction", d, partial(transaction, name=d))
            for d in ("sqlite", "duckdb", "h2")
        ]
        + [("sql_syntax", d, partial(dialect_probe, dialect=d)) for d in DIALECTS]
        + [("sql", d, partial(native, dialect=d)) for d in DIALECTS]
        + [("integration", "sqlite_cleanup", cleanup)]
    )
