"""Opt-in disposable local SQL workers. Only fixed fixture SELECTs cross this boundary."""

from contextlib import closing
from functools import partial
import os
import re
from core import verify

# Constant, dialect-specific examples ensure a generic SQL emulator cannot silently substitute.
FEATURE = {
    "postgres": ("""SELECT ('{"n":7}'::jsonb->>'n')::int""", 7),
    "mysql": ("""SELECT JSON_UNQUOTE(JSON_EXTRACT('{"n":7}', '$.n'))""", "7"),
    "mariadb": ("""SELECT JSON_VALUE('{"n":7}', '$.n')""", "7"),
    "sqlserver": ("""SELECT ISNULL(TRY_CONVERT(int, 'x'), 7)""", 7),
    "oracle": ("""SELECT NVL('', '7') FROM dual""", "7"),
    "snowflake": ("""SELECT PARSE_JSON('{"n":7}'):n::INTEGER""", 7),
    "bigquery": ("SELECT SUM(x) FROM UNNEST([3,4]) AS x", 7),
    "sqlite": ("SELECT typeof(1.0)", "real"),
    "duckdb": ("SELECT list_sum([1,2,4])", 7),
    "h2": ("SELECT SUM(X) FROM SYSTEM_RANGE(1,3)", 6),
}


def service(dialect, port):
    if not 1 <= port <= 65535:
        raise ValueError("bad worker port")
    # Disposable account names are fixed for CI. No ambient driver credential fallback.
    password = os.environ.get("SG_FIXTURE_PASSWORD")
    if not password:
        raise NotImplementedError("missing fixture password")
    args = dict(
        host="127.0.0.1",
        port=port,
        user="sg_fixture",
        password=password,
        database="sg_fixture",
    )
    if dialect == "postgres":
        import psycopg

        args["dbname"] = args.pop("database")
        connect = partial(
            psycopg.connect,
            **args,
            connect_timeout=5,
            options="-c default_transaction_read_only=on -c statement_timeout=3000",
        )
    elif dialect in ("mysql", "mariadb"):
        import pymysql

        connect = partial(
            pymysql.connect,
            **args,
            connect_timeout=5,
            read_timeout=5,
            write_timeout=5,
            init_command="SET SESSION TRANSACTION READ ONLY",
        )
    elif dialect == "sqlserver":
        import pymssql

        connect = partial(
            pymssql.connect, server=args.pop("host"), **args, login_timeout=5, timeout=5
        )
    elif dialect == "oracle":
        import oracledb

        connect = partial(
            oracledb.connect,
            user=args["user"],
            password=password,
            dsn=f"127.0.0.1:{port}/FREEPDB1",
            tcp_connect_timeout=5,
        )
    else:
        raise NotImplementedError("unsupported local service")

    def scalar(sql):
        verify(
            sql.startswith("SELECT ") and not re.search(r";|--|/\*|\x00", sql),
            "unexpected fixture SQL",
        )
        with closing(connect()) as db:
            if dialect == "oracle":
                db.call_timeout = 5000
            with closing(db.cursor()) as cursor:
                cursor.execute(sql)
                values = cursor.fetchmany(2)
                verify(len(values) == len(values[0]) == 1, "unexpected SQL cardinality")
                return values[0][0]

    version = str(
        scalar(
            {
                "sqlserver": "SELECT @@VERSION",
                "oracle": "SELECT banner FROM v$version WHERE ROWNUM = 1",
            }.get(dialect, "SELECT VERSION()")
        )
    )
    verify(
        {
            "postgres": "postgresql" in version.lower(),
            "mysql": "mariadb" not in version.lower()
            and version.startswith(("8.", "9.")),
            "mariadb": "mariadb" in version.lower(),
            "sqlserver": "microsoft sql server" in version.lower(),
            "oracle": "oracle database" in version.lower(),
        }[dialect],
        "unexpected service identity",
    )
    return scalar, version.splitlines()[0][:90]
