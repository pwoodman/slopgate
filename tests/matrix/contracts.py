"""Executable contracts across language boundaries, using disposable inputs only."""

import json
import os
import platform
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from threading import Thread
from core import checked, replace, verify


def abi(root):
    # cdecl, signed values and 32-bit integer widths on both sides.
    if platform.system() == "Windows" and "gnu" not in os.environ.get(
        "RUSTUP_TOOLCHAIN", ""
    ):
        raise NotImplementedError("requires a matched C and Rust toolchain")
    (root / "tax.c").write_text(
        "#include <stdint.h>\nint32_t charge(int32_t n){return n / 100;}\n"
    )
    (root / "main.rs").write_text(
        'extern "C" {fn charge(n:i32)->i32;}\nfn main(){for n in [-101,-100,0,100,101] {println!("{}", unsafe{charge(n)});}}\n'
    )

    def execute():
        checked(root, ["gcc", "-c", "tax.c", "-o", "tax.o"])
        checked(root, ["rustc", "main.rs", "-C", "link-arg=tax.o", "-o", "fee.exe"])
        return [
            int(line) for line in checked(root, [str(root / "fee.exe")]).splitlines()
        ]

    verify(execute() == [-1, -1, 0, 1, 1], "starter rounding was not reproduced")
    replace(root, "tax.c", "n / 100", "n / 100 - (n % 100 < 0)")
    verify(execute() == [-2, -1, 0, 1, 1], "C ABI rounding mismatch")
    return {"values": 5, "consumer": "Rust", "producer": "C"}


def generated(root):
    # Compare wire compatibility with two independent descriptor pools.
    from google.protobuf import descriptor_pool, descriptor_pb2, message_factory
    import sys

    proto = 'syntax = "proto3"; message Invoice { int32 cents = 1; string code = 2; }\n'
    path = root / "invoice.proto"
    path.write_text(proto)

    def message():
        checked(
            root,
            [
                sys.executable,
                "-m",
                "grpc_tools.protoc",
                "--proto_path=.",
                "--descriptor_set_out=schema.bin",
                "invoice.proto",
            ],
        )
        data = descriptor_pb2.FileDescriptorSet.FromString(
            (root / "schema.bin").read_bytes()
        )
        pool = descriptor_pool.DescriptorPool()
        pool.Add(data.file[0])
        return message_factory.GetMessageClass(pool.FindMessageTypeByName("Invoice"))

    client = message()
    payload = client(cents=-103, code="USD").SerializeToString()
    path.write_text(proto.replace("int32", "string"))
    verify(
        message().FromString(payload).cents == "",
        "incompatible field type was silently accepted",
    )
    replace(root, "invoice.proto", "string cents", "int64 cents")
    server = message()
    recovered = server.FromString(payload)
    verify(recovered.cents == -103 and recovered.code == "USD", "wire value mismatch")
    verify(
        client.FromString(server(cents=480).SerializeToString()).cents == 480,
        "old client lost value",
    )
    return {
        "schema": "proto3",
        "oracle": "bidirectional fixture values",
        "full_range_verified": False,
    }


def graphql(root):
    from graphql import build_schema, graphql_sync, validate, parse

    path = root / "store.graphql"
    path.write_text("type Query { amount: String! }")
    query = "{ amount }"

    def check():
        schema = build_schema(path.read_text())
        root_value = {"amount": 0}
        result = graphql_sync(schema, query, root_value=root_value)
        verify(
            not result.errors and validate(schema, parse("{ unknown }")),
            "GraphQL validation failed",
        )
        failure = graphql_sync(schema, query, root_value={"amount": None})
        verify(failure.errors and failure.data is None, "null error masked")
        return result.data["amount"]

    verify(check() == "0", "expected string drift")
    replace(root, "store.graphql", "String!", "Int!")
    verify(type(check()) is int and check() == 0, "wrong field contract")
    return {"checks": ["zero", "unknown field", "null propagation"]}


def pg_api(root):
    import psycopg

    if not os.getenv("SG_FIXTURE_POSTGRES_PORT"):
        raise NotImplementedError("requires disposable local postgres")
    # SQL is a fixed SELECT. IDs and cursors are bound parameters.
    sql = """WITH inventory(tenant,seq,id) AS (VALUES (1,1,'z'),(1,2,'a'),(1,2,'b'),(2,2,'other'))
SELECT id FROM inventory WHERE tenant=%s AND (seq,id)>(%s,%s) ORDER BY seq,id LIMIT 2"""

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_GET(self):
            if self.path == "/bad":
                self.send_error(400)
                return
            if self.path not in ("/items", "/next"):
                self.send_error(404)
                return
            args = (1, 0, "") if self.path == "/items" else (1, 2, "a")
            with psycopg.connect(
                host="127.0.0.1",
                port=os.environ["SG_FIXTURE_POSTGRES_PORT"],
                dbname="sg_fixture",
                user="sg_fixture",
                password=os.environ["SG_FIXTURE_PASSWORD"],
                connect_timeout=4,
                options="-c default_transaction_read_only=on",
            ) as db:
                body = json.dumps(
                    {"items": [r[0] for r in db.execute(sql, args)]}
                ).encode()
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as http:
        thread = Thread(target=http.serve_forever, daemon=True)
        thread.start()
        try:
            client = """type Page = { items: string[] };
async function list() {
 const base = "http://127.0.0.1:PORT";
 const pages: string[] = [];
 for (const path of ["/items","/next","/bad"]) {
  const res = await fetch(base+path, {signal:AbortSignal.timeout(5000)});
  if(!res.ok) {pages.push(String(res.status)); continue}
  const data:Page = await res.json();
  pages.push(...data.items.sort());
 }
 console.log(JSON.stringify(pages));
}
list();
""".replace("PORT", str(http.server_port))
            (root / "consumer.ts").write_text(client)

            def request():
                checked(
                    root,
                    [
                        "tsc",
                        "--strict",
                        "--target",
                        "ES2022",
                        "--skipLibCheck",
                        "consumer.ts",
                    ],
                )
                return json.loads(checked(root, ["node", "consumer.js"]))

            verify(
                request() == ["a", "z", "b", "400"], "ordering failure not reproduced"
            )
            replace(root, "consumer.ts", "data.items.sort()", "data.items")
            verify(
                request() == ["z", "a", "b", "400"],
                "wrong tenant, order or error response",
            )
        finally:
            http.shutdown()
            thread.join(timeout=5)
    return {
        "checks": ["tenant isolation", "order", "tied pagination", "400 propagation"],
        "stack": ["TypeScript", "Python", "PostgreSQL"],
    }


def jobs():
    return [("contract", fn.__name__, fn) for fn in (abi, generated, graphql)]
