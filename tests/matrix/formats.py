"""Consumer-side configuration, schema and infrastructure checks. No apply or deploy."""

import csv
import io
import json
from core import bench, checked, replace, verify, run


def schema(root):
    from jsonschema import Draft202012Validator

    spec = {
        "type": "object",
        "required": ["retries"],
        "properties": {"retries": {"type": "integer", "minimum": 0, "maximum": 4}},
        "additionalProperties": False,
    }
    Draft202012Validator.check_schema(spec)
    validator = Draft202012Validator(spec)
    path = root / "settings.json"
    path.write_text('{"retries": 2, "retries": "0"}')

    def diagnostics():
        return bench.call(root, "probe", kind="config", target=path.name)

    verify(diagnostics()["issues"][0]["code"] == "duplicate_key", "duplicate accepted")
    verify(not validator.is_valid(json.loads(path.read_text())), "type mismatch missed")
    replace(root, path.name, '"retries": 2, "retries": "0"', '"retries": 0')
    verify(
        diagnostics()["status"] == "PASS"
        and validator.is_valid(json.loads(path.read_text())),
        "valid zero rejected",
    )
    verify(
        not any(
            validator.is_valid(v)
            for v in [
                {},
                {"retries": -1},
                {"retries": False},
                {"retries": 1, "extra": 1},
            ]
        ),
        "schema control failed",
    )
    return {"consumer": "JSON Schema 2020-12", "checks": 7}


def xml(root):
    from lxml import etree

    parser = etree.XMLParser(resolve_entities=False, load_dtd=False, no_network=True)
    schema = etree.XMLSchema(
        etree.fromstring(
            b'<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema"><xs:element name="cost" type="xs:nonNegativeInteger"/></xs:schema>',
            parser,
        )
    )
    file = root / "price.xml"
    file.write_text('<!DOCTYPE cost [<!ENTITY amount "12">]><cost>&amount;</cost>')
    check = lambda: bench.call(root, "probe", kind="config", target=file.name)
    verify(check()["status"] == "FAIL", "DTD accepted")
    file.write_text("<cost>-1</cost>")
    valid = lambda: schema.validate(etree.fromstring(file.read_bytes(), parser))
    verify(
        check()["status"] == "PASS" and not valid(), "well-formed invalid value missed"
    )
    replace(root, file.name, "-1", "0")
    verify(check()["status"] == "PASS" and valid(), "XSD repair rejected")
    return {"consumer": "XSD", "checks": ["DTD", "range", "zero"]}


def records(root):
    file = root / "expenses.csv"
    file.write_bytes(b"id,description\r\n1,tools, parts\r\n")

    def check():
        return bench.call(root, "probe", kind="config", target=file.name)

    verify(check()["status"] == "FAIL", "extra column accepted")
    replace(root, file.name, "tools, parts", '"tools, parts"')
    actual = list(csv.reader(io.StringIO(file.read_text())))
    verify(
        actual == [["id", "description"], ["1", "tools, parts"]]
        and check()["status"] == "PASS",
        "round trip",
    )
    verify(file.read_bytes().count(b"\r\n") == 2, "lost CRLF")
    return {
        "consumer": "csv.reader",
        "checks": ["extra column", "CRLF", "quoted comma"],
    }


def helm(root):
    import yaml

    (root / "Chart.yaml").write_text("apiVersion: v2\nname: settings\nversion: 0.1.0\n")
    (root / "templates").mkdir()
    path = "templates/settings.yaml"
    (root / path).write_text(
        "apiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: settings\ndata:\n  retries: {{ .Values.retries }}\n"
    )

    def render():
        text = checked(
            root,
            ["helm", "template", "local", ".", "--set", "retries=0"],
            env={
                "HELM_CACHE_HOME": str(root / "cache"),
                "HELM_CONFIG_HOME": str(root / "config"),
                "HELM_DATA_HOME": str(root / "data"),
            },
        )
        doc = yaml.safe_load(text)
        verify(
            doc["kind"] == "ConfigMap" and doc["apiVersion"] == "v1",
            "unexpected template",
        )
        return doc["data"]["retries"]

    verify(type(render()) is int, "unquoted numeric value was missed")
    replace(root, path, ".Values.retries", ".Values.retries | quote")
    verify(render() == "0", "numeric string did not round trip")
    return {"consumer": "helm template", "cluster": "UNVERIFIED"}


def terraform(root):
    path = "settings.tf"
    (root / path).write_text(
        'variable "retries" {\n  type = number\n  default = 0\n}\noutput "value" { value = var.retrise }\n'
    )

    def validate():
        child = run(
            root,
            ["terraform", "validate", "-json"],
            env={
                "CHECKPOINT_DISABLE": "1",
                "TF_IN_AUTOMATION": "1",
                "TF_CLI_CONFIG_FILE": str(root / "empty.tfrc"),
            },
        )
        return child.returncode, json.loads(child.stdout)

    (root / "empty.tfrc").write_text("disable_checkpoint = true\n")
    code, report = validate()
    verify(
        code != 0
        and any(
            "undeclared input variable" in d["summary"].lower()
            for d in report["diagnostics"]
        ),
        "wrong validation error",
    )
    replace(root, path, "var.retrise", "var.retries")
    code, report = validate()
    verify(
        code == 0 and report["valid"] and not report["error_count"], "invalid Terraform"
    )
    return {"consumer": "terraform validate", "providers": 0, "deployed": False}


def dockerfile(root):
    from dockerfile_parse import DockerfileParser

    path = root / "Dockerfile"
    path.write_text("FROM scratch\nCOPY app /app\nENTRYPOINT /app\n")

    def form():
        entry = DockerfileParser(path=str(root)).structure[-1]
        verify(entry["instruction"] == "ENTRYPOINT", "wrong Dockerfile entry")
        return entry["value"]

    verify(form() == "/app", "expected shell form")
    replace(root, path.name, "ENTRYPOINT /app", 'ENTRYPOINT ["/app"]')
    verify(json.loads(form()) == ["/app"], "expected exec form")
    return {"consumer": "DockerfileParser", "build": "UNVERIFIED"}


def jobs():
    return [("configuration", fn.__name__, fn) for fn in (schema, xml, records)] + [
        ("infrastructure", fn.__name__, fn) for fn in (helm, terraform, dockerfile)
    ]
