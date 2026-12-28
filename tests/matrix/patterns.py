"""Pinned ASCII span contract, plus separate engine-specific syntax checks."""

from functools import partial
from core import bench, checked, run, verify, tool

PROGRAMS = {
    "python": (
        "span.py",
        r"""import re
m=re.search(r'item-([0-9]+)',"a item-042 z")
print(m.start(),m.end(),m[1],re.sub(r'item-([0-9]+)',r'id:\1','a item-042 z'))
""",
        ["python", "-I", "span.py"],
    ),
    "ecmascript": (
        "span.js",
        r"""const p=/item-([0-9]+)/,s='a item-042 z',m=s.match(p);
console.log(m.index,m.index+m[0].length,m[1],s.replace(p,"id:$1"));""",
        ["node", "span.js"],
    ),
    "pcre2": (
        "span.php",
        r"""<?php $p='/item-([0-9]+)/'; $s='a item-042 z'; preg_match($p,$s,$m,PREG_OFFSET_CAPTURE);
echo $m[0][1].' '.($m[0][1]+strlen($m[0][0])).' '.$m[1][0].' '.preg_replace($p,'id:$1',$s);""",
        ["php", "span.php"],
    ),
    "dotnet": (
        "span.ps1",
        r'''$s='a item-042 z'; $re=[regex]'item-([0-9]+)'; $m=$re.Match($s)
Write-Output "$($m.Index) $($m.Index+$m.Length) $($m.Groups[1].Value) $($re.Replace($s,'id:$1'))"''',
        [
            "pwsh" if tool("pwsh") else "powershell",
            "-NonInteractive",
            "-NoProfile",
            "-Command",
            "-",
        ],
    ),
    "java": (
        "Span.java",
        r"""import java.util.regex.Pattern;
class Span { public static void main(String[] a) {
var m=Pattern.compile("item-([0-9]+)").matcher("a item-042 z");
if(!m.find())throw new AssertionError();
System.out.println(m.start()+" "+m.end()+" "+m.group(1)+" "+m.replaceAll("id:$1"));}}""",
        ["java", "Span.java"],
    ),
    "go": (
        "span.go",
        r"""package main
import ("regexp";"fmt")
func main(){s:="a item-042 z"; r:=regexp.MustCompile("item-([0-9]+)"); m:=r.FindStringSubmatchIndex(s)
fmt.Println(m[0],m[1],s[m[2]:m[3]],r.ReplaceAllString(s,"id:$1"))}""",
        ["go", "run", "span.go"],
    ),
    "ruby": (
        "span.rb",
        r"""s="a item-042 z"
p=/item-([0-9]+)/
m=p.match(s)
puts [m.begin(0),m.end(0),m[1],s.sub(p,'id:\1')].join(' ')""",
        ["ruby", "span.rb"],
    ),
}


def exercise(root, name):
    api_name = {
        "python": "python",
        "ecmascript": "node",
        "pcre2": "php",
        "ruby": "ruby",
        "dotnet": "dotnet",
        "go": "go",
        "java": "java",
        "posix_ere": "grep",
        "posix_bre": "grep",
    }.get(name)
    if api_name and not tool(api_name):
        raise FileNotFoundError(api_name)
    rx = r"item-\([0-9][0-9]*\)" if name == "posix_bre" else "item-([0-9]+)"
    native = bench.call(
        root, "probe", kind="regex", target=rx, sample="a item-042 z", engine=name
    )
    verify(
        native["engine"] == name and native["matches"][0][0] == [2, 10],
        "MCP native engine span",
    )
    if not name.startswith("posix"):
        verify(native["matches"][0][1] == [7, 10], "MCP native capture span")
    prefix = "\U0001f642\u00e9"
    units = {
        "python": ("code points", 2),
        "ruby": ("code points", 2),
        "dotnet": ("UTF-16 code units", 3),
        "java": ("UTF-16 code units", 3),
        "ecmascript": ("UTF-16 code units", 3),
    }
    unit, start = units.get(name, ("UTF-8 bytes", 6))
    replacement = (
        {}
        if name.startswith("posix")
        else {"replacement": r"id:\1" if name in ("ruby", "python") else "id:$1"}
    )
    extra = bench.call(
        root,
        "probe",
        kind="regex",
        target=rx,
        sample=prefix + "ITEM-042 item-z",
        engine=name,
        flags="i",
        **replacement,
    )
    verify(
        extra.get("unit") == unit
        and len(extra["matches"]) == 1
        and extra["matches"][0][0] == [start, start + 8],
        "wrong Unicode offsets " + str(extra)[:180],
    )
    if replacement:
        verify(
            extra.get("replacement") == prefix + "id:042 item-z",
            "Unicode replacement mismatch",
        )
    if name == "rust":
        r = bench.call(
            root,
            "probe",
            kind="regex",
            target=r"item-([0-9]+)",
            sample="a item-042 z",
            replacement="id:$1",
        )
        verify(
            r["matches"] == [[[2, 10], [7, 10]]] and r["replacement"] == "a id:042 z",
            "Rust capture spans",
        )
        return dict(engine=name, spans=r["matches"])
    if name.startswith("posix"):
        ere = name == "posix_ere"
        pat = r"item-([0-9]+)" if ere else r"item-\([0-9][0-9]*\)"
        (root / "pattern.sed").write_bytes((r"s/" + pat + r"/id:\1/" + "\n").encode())
        result = checked(
            root,
            ["sed", *(["-E"] if ere else []), "-f", "pattern.sed"],
            input_text="a item-042 z\na item- z\n",
        )
        verify(result == "a id:042 z\na item- z", "sed match or near miss")
        return dict(engine=name, replacement=result)
    file, src, argv = PROGRAMS[name]
    (root / file).write_text(src, encoding="utf8")
    output = checked(root, argv, input_text=src + "\n" if name == "dotnet" else None)
    verify(output == "2 10 042 a id:042 z", output[:90])
    # An altered class must break the exact span oracle.
    invalid = src.replace("[0-9]", "[0-3]")
    (root / file).write_text(invalid, encoding="utf8")
    bad = run(root, argv, input_text=invalid + "\n" if name == "dotnet" else None)
    verify(
        bad.returncode == 0 and bad.stdout.strip() != "2 10 042 a id:042 z",
        "negative control did not run cleanly",
    )
    return dict(engine=name, observed=output)


def jobs():
    return [
        ("regex", n, partial(exercise, name=n))
        for n in [*PROGRAMS, "rust", "posix_bre", "posix_ere"]
    ]
