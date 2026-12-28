"""Disposable Windows SQL fixtures on random IPv4 loopback ports, no system service."""

import argparse
from contextlib import contextmanager, ExitStack, closing
import os
from pathlib import Path
import secrets
import socket
import subprocess as sp
import sys
import tempfile
import time
import psycopg
import pymysql
from core import ROOT, bench, verify, execute
import database

BASE = ROOT / "target/matrix-env/archives"


def port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return str(s.getsockname()[1])


def cmd(cwd, *args):
    # A detached backend can inherit a capture pipe and keep communicate() waiting.
    with (cwd / "startup.log").open("wb") as output:
        result = sp.run(
            args, cwd=cwd, stdin=sp.DEVNULL, stdout=output, stderr=output, timeout=90
        )
    if result.returncode:
        raise RuntimeError(
            Path(args[0]).name
            + " failed: "
            + (cwd / "startup.log").read_text(errors="replace")[-360:]
        )


@contextmanager
def postgres(tmp, password):
    pg = BASE / "postgresql/pgsql/bin"
    data = tmp / "pgdata"
    pw = tmp / "initial"
    pw.write_text(password + "\n")
    cmd(
        tmp,
        pg / "initdb.exe",
        "--auth=scram-sha-256",
        "--no-sync",
        "--locale=C",
        "--encoding=UTF8",
        "-D",
        data,
        "--username=sg_fixture",
        "--pwfile=" + str(pw),
    )
    pw.unlink()
    number = port()

    def ctl(*args):
        cmd(tmp, pg / "pg_ctl.exe", "-D", data, "-w", "-t", "30", *args)

    try:
        ctl("start", "-l", tmp / "postgres.log", "-o", "-h 127.0.0.1 -p " + number)
        with psycopg.connect(
            host="127.0.0.1",
            dbname="postgres",
            user="sg_fixture",
            port=int(number),
            password=password,
            autocommit=True,
            connect_timeout=5,
        ) as conn:
            conn.execute("CREATE DATABASE sg_fixture")
        yield number
    finally:
        if (data / "postmaster.pid").exists():
            ctl("stop", "-m", "fast")


@contextmanager
def maria(tmp, password, dialect="mariadb"):
    mysql = dialect == "mysql"
    base = BASE / (
        "mysql/mysql-8.4.11-winx64" if mysql else "mariadb/mariadb-13.1.2-winx64"
    )
    daemon = base / ("bin/mysqld.exe" if mysql else "bin/mariadbd.exe")
    data = tmp / dialect
    number = port()
    master = secrets.token_hex(18)
    opts = [
        "--no-defaults",
        "--basedir=" + str(base),
        "--datadir=" + str(data),
        "--bind-address=127.0.0.1",
        "--port=" + number,
        "--skip-name-resolve",
        "--log-error=" + str(tmp / (dialect + ".log")),
    ]
    init = tmp / "init.sql"
    if mysql:
        cmd(tmp, daemon, *opts, "--initialize")
        # The generated root password is discarded with the private data directory.
        init.write_text(
            "CREATE USER 'fixture_admin'@'127.0.0.1' IDENTIFIED BY '" + master + "';\n"
            "GRANT CREATE, CREATE USER, CREATE TEMPORARY TABLES, SELECT, SHUTDOWN ON *.* TO 'fixture_admin'@'127.0.0.1' WITH GRANT OPTION;\n"
        )
        opts.extend(["--no-monitor", "--mysqlx=OFF", "--init-file=" + str(init)])
    else:
        cmd(
            tmp,
            base / "bin/mariadb-install-db.exe",
            "--datadir=" + str(data),
            "--password=" + master,
            "--port=" + number,
        )
    with sp.Popen(
        [daemon, *opts], cwd=tmp, stdin=sp.DEVNULL, stdout=sp.DEVNULL, stderr=sp.DEVNULL
    ) as proc:
        db = None
        try:
            for _ in range(40):
                if proc.poll() is not None:
                    break
                try:
                    db = pymysql.connect(
                        host="127.0.0.1",
                        user="fixture_admin" if mysql else "root",
                        password=master,
                        port=int(number),
                        connect_timeout=1,
                        read_timeout=5,
                    )
                    break
                except pymysql.OperationalError:
                    time.sleep(0.25)
            verify(db is not None, dialect + " did not start")
            if mysql:
                init.unlink()
            with closing(db.cursor()) as cursor:
                cursor.execute("CREATE DATABASE sg_fixture")
                cursor.execute(
                    "CREATE USER 'sg_fixture'@'127.0.0.1' IDENTIFIED BY %s", (password,)
                )
                cursor.execute(
                    "GRANT SELECT, CREATE TEMPORARY TABLES ON sg_fixture.* TO 'sg_fixture'@'127.0.0.1'"
                )
            yield number
        finally:
            try:
                if db:
                    with closing(db), closing(db.cursor()) as cursor:
                        cursor.execute("SHUTDOWN")
                    proc.wait(timeout=12)
            finally:
                if proc.poll() is None:
                    proc.kill()
                    proc.wait(timeout=10)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--binary", type=Path, default=bench.BINARY)
    p.add_argument("--out", type=Path, required=True)
    p.add_argument(
        "--engine", choices=["postgres", "mariadb", "mysql"], action="append"
    )
    args = p.parse_args()
    if args.out.exists():
        p.error("select a fresh path")
    bench.BINARY = args.binary.resolve(strict=True)
    chosen = args.engine or ["postgres", "mariadb", "mysql"]
    with (
        tempfile.TemporaryDirectory(prefix="sg-db-", dir=ROOT / "target") as tmp,
        ExitStack() as pool,
    ):
        password = secrets.token_hex(20)
        os.environ["SG_FIXTURE_PASSWORD"] = password
        for dialect in chosen:
            from functools import partial

            fn = postgres if dialect == "postgres" else partial(maria, dialect=dialect)
            os.environ["SG_FIXTURE_" + dialect.upper() + "_PORT"] = pool.enter_context(
                fn(Path(tmp), password)
            )
        jobs = [j for j in database.jobs() if j[1] in chosen]
        from transactions import transaction

        def connect_owned(name):
            settings = dict(
                host="127.0.0.1",
                port=int(os.environ["SG_FIXTURE_" + name.upper() + "_PORT"]),
                user="sg_fixture",
                password=password,
                connect_timeout=5,
            )
            if name == "postgres":
                return psycopg.connect(
                    **settings, dbname="sg_fixture", options="-c statement_timeout=5000"
                ), psycopg.errors.UniqueViolation
            return pymysql.connect(
                **settings, database="sg_fixture", read_timeout=5, write_timeout=5
            ), pymysql.IntegrityError

        for name in chosen:
            jobs.append(
                (
                    "transaction",
                    name,
                    partial(
                        transaction, name=name, fixture=partial(connect_owned, name)
                    ),
                )
            )
        if "postgres" in chosen:
            from contracts import pg_api

            jobs.append(("contract", "pg_api", pg_api))
        result = execute(jobs, args.out, workers=1)
    sys.exit(result)
