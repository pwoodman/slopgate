"""Local API consumers. Each repair changes a contract or client, never the server oracle."""

import json
from core import verify, replace


def openapi(root):
    from openapi_spec_validator import validate
    from openapi_spec_validator.validation.exceptions import OpenAPIValidationError
    from jsonschema import Draft202012Validator

    path = root / "openapi.json"
    response = {
        "type": "object",
        "required": ["total"],
        "properties": {"total": {"type": "integer", "minimum": 0}},
    }
    spec = {
        "openapi": "3.1.0",
        "info": {"title": "Orders", "version": "1.3.0"},
        "paths": {
            "/orders/{id}": {
                "get": {
                    "operationId": "getOrder",
                    "parameters": [
                        {
                            "name": "orderId",
                            "in": "path",
                            "required": True,
                            "schema": {"type": "integer"},
                        }
                    ],
                    "responses": {
                        "200": {
                            "description": "Total in cents",
                            "content": {"application/json": {"schema": response}},
                        }
                    },
                }
            }
        },
    }
    path.write_text(json.dumps(spec))
    try:
        validate(spec)
    except OpenAPIValidationError as e:
        verify("id" in str(e), "unrelated schema error")
    else:
        raise ValueError("unbound order id accepted")
    replace(root, path.name, '"orderId"', '"id"')
    repaired = json.loads(path.read_text())
    validate(repaired)
    contract = Draft202012Validator(
        repaired["paths"]["/orders/{id}"]["get"]["responses"]["200"]["content"][
            "application/json"
        ]["schema"]
    )
    verify(
        [
            contract.is_valid(body)
            for body in (
                {"total": 0},
                {"total": 129},
                {"total": "129"},
                {},
                {"total": -1},
            )
        ]
        == [True, True, False, False, False],
        "payload oracle",
    )
    return dict(
        version=repaired["openapi"], response_cases=5, unbound_path_rejected=True
    )


def websocket(root):
    from websockets.sync.server import serve
    from websockets.sync.client import connect
    from threading import Thread

    path = root / "subscriber.json"
    path.write_text(json.dumps({"protocol": "v1", "after": 12}))

    def handle(ws):
        request = json.loads(ws.recv(timeout=5))
        if request["protocol"] != "v2":
            ws.close(1002, "unsupported version")
            return
        for seq in [11, 12, 13, 14]:
            if seq > request["after"]:
                ws.send(json.dumps({"seq": seq}))
        ws.close(1000)

    with serve(handle, "127.0.0.1", 0, compression=None, close_timeout=3) as server:
        thread = Thread(target=server.serve_forever, daemon=True)
        thread.start()

        def read():
            from websockets.exceptions import ConnectionClosed

            port = server.socket.getsockname()[1]
            with connect(
                f"ws://127.0.0.1:{port}", proxy=None, open_timeout=5, close_timeout=3
            ) as ws:
                ws.send(path.read_text())
                records = []
                try:
                    while len(records) < 5:
                        records.append(json.loads(ws.recv(timeout=4))["seq"])
                except ConnectionClosed as e:
                    return records, e.rcvd.code
                raise ValueError("too many records")

        try:
            verify(read() == ([], 1002), "version fault missing")
            replace(root, path.name, '"v1"', '"v2"')
            verify(read() == ([13, 14], 1000), "cursor boundary")
            replace(root, path.name, "12", "14")
            verify(read() == ([], 1000), "reconnect replayed existing events")
        finally:
            server.shutdown()
            thread.join(timeout=3)
    return dict(version_fault=1002, observed=[13, 14], reconnect_new=0)


def soap(root):
    import zeep
    from zeep.exceptions import Fault
    from lxml import etree
    from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
    from threading import Thread
    import requests

    path = root / "rates.wsdl"

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_POST(self):
            content = self.rfile.read(int(self.headers["Content-Length"]))
            tree = etree.fromstring(
                content, etree.XMLParser(resolve_entities=False, no_network=True)
            )
            accepted = (
                tree.find(".//{urn:rates}Amount").text == "7"
                and self.headers.get("SOAPAction") == '"urn:rate"'
            )
            body = (
                '<Fee xmlns="urn:rates">14</Fee>'
                if accepted
                else "<s:Fault><faultcode>s:Client</faultcode><faultstring>contract mismatch</faultstring></s:Fault>"
            )
            envelope = f'<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"><s:Body>{body}</s:Body></s:Envelope>'
            self.send_response(200)
            self.send_header("Content-Type", "text/xml")
            self.end_headers()
            self.wfile.write(envelope.encode())

    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as http:
        thread = Thread(target=http.serve_forever, daemon=True)
        thread.start()
        path.write_text(f"""<definitions xmlns="http://schemas.xmlsoap.org/wsdl/" xmlns:x="http://www.w3.org/2001/XMLSchema" xmlns:soap="http://schemas.xmlsoap.org/wsdl/soap/" xmlns:t="urn:rates" targetNamespace="urn:rates">
<types><x:schema targetNamespace="urn:rates"><x:element name="Amount" type="x:int"/><x:element name="Fee" type="x:int"/></x:schema></types>
<message name="In"><part name="amount" element="t:Amount"/></message>
<message name="Out"><part name="fee" element="t:Fee"/></message>
<portType name="Rates"><operation name="Rate"><input message="t:In"/><output message="t:Out"/></operation></portType>
<binding name="Calls" type="t:Rates"><soap:binding style="document" transport="http://schemas.xmlsoap.org/soap/http"/><operation name="Rate"><soap:operation soapAction="urn:old"/><input><soap:body use="literal"/></input><output><soap:body use="literal"/></output></operation></binding>
<service name="Fees"><port name="Ledger" binding="t:Calls"><soap:address location="http://127.0.0.1:{http.server_port}/rate"/></port></service></definitions>""")
        try:
            with requests.Session() as session:
                session.trust_env = False
                transport = zeep.Transport(
                    session=session, timeout=4, operation_timeout=5
                )

                def client():
                    return zeep.Client(
                        str(path),
                        transport=transport,
                        settings=zeep.Settings(
                            forbid_dtd=True, forbid_entities=True, forbid_external=True
                        ),
                    )

                try:
                    client().service.Rate(7)
                except Fault as e:
                    verify("contract mismatch" in str(e), "wrong failure")
                else:
                    raise ValueError("application fault hidden by status")
                replace(root, path.name, "urn:old", "urn:rate")
                verify(client().service.Rate(7) == 14, "unexpected fee")
        finally:
            http.shutdown()
            thread.join(timeout=3)
    return dict(fault_http_status=200, amount=7, result=14)


def jobs():
    return [("contract", fn.__name__, fn) for fn in (openapi, websocket, soap)]
