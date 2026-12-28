"""Disposable database checks. Only in-memory or local_db.py-owned connections."""

from contextlib import closing
from decimal import Decimal
from core import verify, checked
import sqlite3
import os
import hashlib


def transaction(root, name, fixture=None):
    if name == "sqlite":
        db = sqlite3.connect(":memory:")
        duplicate = sqlite3.IntegrityError
    elif name == "duckdb":
        import duckdb

        db = duckdb.connect(config={"enable_external_access": False, "threads": 1})
        duplicate = duckdb.ConstraintException
    elif name == "h2":
        return h2(root)
    else:
        if fixture is None:
            raise ValueError("requires a connection created by local_db")
        db, duplicate = fixture()
    with closing(db):
        with closing(db.cursor()) as c:
            bind = "%s" if fixture else "?"
            timestamp = "DATETIME" if name in ("mariadb", "mysql") else "TIMESTAMP"
            c.execute(
                f"CREATE TEMPORARY TABLE events(id INTEGER PRIMARY KEY, owner_id INTEGER NOT NULL, label VARCHAR(70), amount DECIMAL(12,2) NOT NULL, created_at {timestamp} NOT NULL)"
            )
            insert = "INSERT INTO events VALUES(" + ",".join([bind] * 5) + ")"
            original = (1, 3, "O'Reilly; %_?", "12.30", "2024-02-29 23:59:59")
            c.execute(insert, original)
            c.execute(insert, (2, 3, None, "0.00", "2024-03-01 00:00:00"))
            c.execute(insert, (3, 4, "other", "17.10", "2024-02-29 18:00:00"))

            def commit():
                if name == "duckdb":
                    c.execute("COMMIT")
                else:
                    db.commit()

            def start():
                if name == "duckdb":
                    c.execute("BEGIN TRANSACTION")

            def undo():
                if name == "duckdb":
                    c.execute("ROLLBACK")
                else:
                    db.rollback()

            if name != "duckdb":
                db.commit()
            start()
            try:
                c.execute(insert, original)
            except duplicate:
                undo()
            else:
                raise ValueError("duplicate insert succeeded")
            c.execute(
                "SELECT id,label,amount FROM events WHERE owner_id="
                + bind
                + " AND created_at<"
                + bind
                + " ORDER BY created_at,id",
                (3, "2024-03-01 00:00:00"),
            )
            rows = c.fetchall()
            verify(
                len(rows) == 1
                and rows[0][:2] == original[:1] + original[2:3]
                and Decimal(str(rows[0][2])) == Decimal("12.30"),
                "timestamp, quoting, tenant or decimal discrepancy",
            )
            c.execute(
                "ALTER TABLE events ADD COLUMN revision INTEGER DEFAULT 1 NOT NULL"
            )
            if name != "duckdb":
                db.commit()
            start()
            c.execute("UPDATE events SET revision=2 WHERE id=1")
            c.execute("DELETE FROM events WHERE id=2")
            c.execute("SELECT id,revision FROM events ORDER BY id")
            verify(
                list(c.fetchall()) == [(1, 2), (3, 1)], "update or delete did not run"
            )
            undo()
            c.execute("SELECT id,revision,label FROM events ORDER BY id")
            verify(
                list(c.fetchall())
                == [(1, 1, original[2]), (2, 1, None), (3, 1, "other")],
                "rollback or default mismatch",
            )
            start()
            c.execute("DELETE FROM events WHERE id=2")
            commit()
            c.execute("SELECT COUNT(*) FROM events")
            verify(c.fetchone() == (2,), "commit lost")
    return dict(
        temporary=True,
        bindings=True,
        duplicate_rejected=True,
        rollback=True,
        migration_default=1,
        committed_rows=2,
    )


def h2(root):
    from database import H2, H2_SHA

    if not H2.is_file():
        raise FileNotFoundError("H2 jar")
    verify(hashlib.sha256(H2.read_bytes()).hexdigest() == H2_SHA, "H2 digest mismatch")
    (root / "TestLedger.java").write_text("""import java.sql.*;
public class TestLedger {
 public static void main(String[] args) throws Exception {
  try (Connection db=DriverManager.getConnection("jdbc:h2:mem:check");Statement q=db.createStatement()){
   q.execute("CREATE TABLE ledger(id int primary key, amt decimal(10,2), label varchar(60), dt timestamp)");
   try(PreparedStatement ins=db.prepareStatement("INSERT INTO ledger VALUES(?,?,?,?)")){
    ins.setInt(1,1); ins.setBigDecimal(2,new java.math.BigDecimal("12.30")); ins.setString(3,"O'Reilly; %_?"); ins.setTimestamp(4,Timestamp.valueOf("2024-02-29 23:59:59"));ins.executeUpdate();
    try{ins.executeUpdate();throw new AssertionError("duplicate");}catch(SQLException err){if(!"23505".equals(err.getSQLState()))throw err;}
   }
   q.execute("ALTER TABLE ledger ADD COLUMN revision int default 1 not null");
   db.setAutoCommit(false);
   if(q.executeUpdate("UPDATE ledger SET revision=2")!=1 || q.executeUpdate("DELETE FROM ledger")!=1)throw new AssertionError();
   db.rollback();
   try(ResultSet rows=q.executeQuery("SELECT revision,amt,label FROM ledger WHERE dt<'2024-03-01 00:00:00'")){
    if(!rows.next() || rows.getInt(1)!=1 || !"12.30".equals(rows.getString(2)) || !"O'Reilly; %_?".equals(rows.getString(3)) || rows.next())throw new AssertionError();
   }
   if(q.executeUpdate("DELETE FROM ledger")!=1)throw new AssertionError();
   db.commit();
   try(ResultSet rows=q.executeQuery("SELECT COUNT(*) FROM ledger")){
    if(!rows.next()||rows.getInt(1)!=0)throw new AssertionError();
   }
   System.out.println("ledger-ok");
  }
 }
}
""")
    checked(root, ["javac", "TestLedger.java"])
    verify(
        checked(root, ["java", "-cp", "." + os.pathsep + str(H2), "TestLedger"])
        == "ledger-ok",
        "H2 failed",
    )
    return dict(
        temporary=True,
        bindings=True,
        duplicate_rejected=True,
        rollback=True,
        migration_default=1,
        committed_rows=0,
    )
