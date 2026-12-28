// Only fixed local SQL fixtures from database.py go to this disposable engine.
const fs = require("node:fs");
const {PGlite} = require(require.resolve("@electric-sql/pglite", {paths:[__dirname+"/postgres",__dirname+"/../../target/matrix-env/postgres"]}));
(async () => {
  const db = new PGlite();
  try {
    const queries = JSON.parse(fs.readFileSync(0, "utf8"));
    const rows = [];
    for (const sql of queries) {
      const r = await db.query(sql);
      if (r.rows.length !== 1 || Object.keys(r.rows[0]).length !== 1) throw Error("expected a scalar");
      rows.push(Number(Object.values(r.rows[0])[0]));
    }
    const version = (await db.query("select version() AS v")).rows[0].v;
    console.log(JSON.stringify({rows, version}));
  } finally { await db.close(); }
})().catch(e=>{console.error(e.message);process.exitCode=1;});
