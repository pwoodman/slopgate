"""Syntax probes are independent of native execution and semantic resolution."""

from functools import partial
import hashlib
from languages import CASES
from core import bench, verify

EXTRA = {
    "powershell": (
        "a.ps1",
        "function Get-Fee { param([int] $x); if ($x -ge 50) { 0 } else { 7 } }",
    ),
    "bash": ("a.bash", 'fee() { if [[ "$1" -ge 50 ]]; then echo 0; else echo 7; fi; }'),
    "fish": ("a.fish", "function fee\n echo 0\nend\n"),
    "html": ("a.html", '<form><input name="amount" type="number"></form>'),
    "css": ("a.css", "@media (max-width: 700px) { form { width: 100%; } }"),
    "terraform": ("a.tf", 'variable "retention_days" { default = 7 }\n'),
    "json": ("a.json", '{"fee": 7}'),
    "yaml": ("a.yaml", "settings:\n  fee: 7\n"),
    "toml": ("a.toml", "[settings]\nfee=7\n"),
    "tsx": ("a.tsx", "export const Panel = () => <div>ready</div>;"),
}
BROKEN = {
    "python": "def fee(:\n    pass",
    "javascript": "function fee( {",
    "rust": "pub fn fee( {",
    "java": "class C { int x = ; }",
    "go": "package main\nfunc fee( {",
    "json": '{"fee":}',
    "toml": "[settings\nfee=7",
    "bash": "if true; then echo fee\n",
    "typescript": "function fee(x: ) {",
    "c": "int fee( {",
    "cpp": "class X{int x = ;};",
    "csharp": "class C{int x = ;}",
}


def syntax(root, name):
    file, source = CASES[name][:2] if name in CASES else EXTRA[name]

    def probe(text):
        raw = (text + "\n").encode()
        (root / file).write_bytes(raw)
        result = bench.call(root, "probe", kind="syntax", target=file)
        verify(
            result["grammar"] == name and result["native_status"] == "UNVERIFIED",
            "grammar or native status mismatch",
        )
        verify(
            result["expected_hash"] == hashlib.sha256(raw).hexdigest(),
            "wrong input digest",
        )
        return result

    # Keep known false alarms in a separate row alongside a conventional positive example.
    if name == "groovy":
        source = "def fee(int x) { return x > 50 ? 0 : 7; }\nprintln([49,50,51].collect{fee(it)}.join(','))"
    if name == "vba":
        source = "Public Function Fee(x As Long) As Long\nIf x > 50 Then\n  Fee = 0\nElse\n  Fee = 7\nEnd If\nEnd Function"
    parsed = probe(source)
    verify(
        parsed["status"] == "PASS" and parsed["issue_count"] == 0,
        str(parsed["issues"])[:180],
    )
    if name in BROKEN:
        malformed = probe(BROKEN[name])
        verify(
            malformed["status"] == "FAIL" and malformed["issues"][0]["line"] > 0,
            "malformed syntax accepted",
        )
    return dict(grammar=name, malformed_control=name in BROKEN, parser="tree-sitter")


def variants(root, name):
    file, source = CASES[name][:2]
    (root / file).write_bytes((source + "\n").encode())
    result = bench.call(root, "probe", kind="syntax", target=file)
    if result["status"] != "PASS":
        raise NotImplementedError(
            name + " compact syntax rejected by grammar, confirm with native runtime"
        )
    return {"grammar": name, "variant": "compact"}


def jobs():
    return [("grammar", n, partial(syntax, name=n)) for n in [*CASES, *EXTRA]] + [
        ("syntax_variant", n + "_compact", partial(variants, name=n))
        for n in ("groovy", "vba")
    ]
