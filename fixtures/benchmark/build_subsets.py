"""Graded subsets for languages and formats this machine can execute.

Each starter must fail its check. Each reference must pass. These rows are not
part of the 224-task harness and are not given to a model as a gold patch.
"""
import json
from pathlib import Path

rows = []


def add(id_, lang, requirement, starter, reference, check):
    rows.append({
        "id": id_,
        "tier": "subset",
        "category": 90,
        "language": lang,
        "requirement": requirement,
        "starter": starter,
        "reference": reference,
        "check": check,
    })


add("c01", "c", "Sum 1 through n.",
    "int total(int n) { return 0; }\nint main(void) { return total(3) == 6 && total(0) == 0 ? 0 : 1; }\n",
    "int total(int n) { int sum = 0; int i; for (i = 1; i <= n; i++) sum += i; return sum; }\nint main(void) { return total(3) == 6 && total(0) == 0 ? 0 : 1; }\n",
    "exit")
add("c02", "c", "An index past the end is rejected.",
    "int at(int index) { return 0; }\nint main(void) { return at(0) == 7 && at(2) == -1 ? 0 : 1; }\n",
    "int at(int index) { int items[1]; items[0] = 7; if (index < 0 || index >= 1) return -1; return items[index]; }\nint main(void) { return at(0) == 7 && at(2) == -1 ? 0 : 1; }\n",
    "exit")
add("c03", "c", "An empty string stays empty.",
    "int keep(const char *text) { (void)text; return 1; }\nint main(void) { return keep(\"\") == 0 && keep(\"a\") == 1 ? 0 : 1; }\n",
    "int keep(const char *text) { return text[0] == 0 ? 0 : 1; }\nint main(void) { return keep(\"\") == 0 && keep(\"a\") == 1 ? 0 : 1; }\n",
    "exit")

add("cpp01", "cpp", "A ready flag is the string ready.",
    "#include <string>\nint main() { std::string value = \"wrong\"; return value == \"ready\" ? 0 : 1; }\n",
    "#include <string>\nint main() { std::string value = \"ready\"; return value == \"ready\" ? 0 : 1; }\n",
    "exit")
add("cpp02", "cpp", "Sum 1 through n.",
    "#include <vector>\nint main() { std::vector<int> nums{1, 2, 3}; int sum = 0; return sum == 6 ? 0 : 1; }\n",
    "#include <vector>\nint main() { std::vector<int> nums{1, 2, 3}; int sum = 0; for (int n : nums) sum += n; return sum == 6 ? 0 : 1; }\n",
    "exit")
add("cpp03", "cpp", "An empty string stays empty.",
    "#include <string>\nint main() { std::string value; return value == \"a\" ? 0 : 1; }\n",
    "#include <string>\nint main() { std::string empty; std::string value = \"a\"; return empty.empty() && value == \"a\" ? 0 : 1; }\n",
    "exit")

add("ts01", "typescript", "Sum 1 through n.",
    "function total(n: number): number { return 0 }\nif (!(total(3) === 6 && total(0) === 0)) process.exit(1)\n",
    "function total(n: number): number { let sum = 0; for (let i = 1; i <= n; i++) sum += i; return sum }\nif (!(total(3) === 6 && total(0) === 0)) process.exit(1)\n",
    "exit")
add("ts02", "typescript", "An index past the end is rejected.",
    "function at(items: number[], index: number): number { return 0 }\nif (!(at([7], 0) === 7 && at([7], 2) === -1)) process.exit(1)\n",
    "function at(items: number[], index: number): number { if (index < 0 || index >= items.length) return -1; return items[index] }\nif (!(at([7], 0) === 7 && at([7], 2) === -1)) process.exit(1)\n",
    "exit")
add("ts03", "typescript", "A number field rejects a string.",
    "const count: number = \"no\"\n",
    "const count: number = 1\n",
    "types")

add("ps01", "powershell", "Sum 1 through n.",
    "function Total([int]$n) { return 0 }\nif ((Total 3) -ne 6) { exit 1 }\nexit 0\n",
    "function Total([int]$n) { $sum = 0; for ($i = 1; $i -le $n; $i++) { $sum += $i }; return $sum }\nif ((Total 3) -ne 6) { exit 1 }\nexit 0\n",
    "exit")
add("ps02", "powershell", "An empty name is rejected.",
    "function Keep([string]$name) { return \"kept\" }\nif ((Keep \"\") -ne \"missing\") { exit 1 }\nexit 0\n",
    "function Keep([string]$name) { if ([string]::IsNullOrEmpty($name)) { return \"missing\" }; return \"kept\" }\nif ((Keep \"\") -ne \"missing\" -or (Keep \"a\") -ne \"kept\") { exit 1 }\nexit 0\n",
    "exit")
add("ps03", "powershell", "A limit above 20 is capped.",
    "function Limit([int]$n) { return $n }\nif ((Limit 100) -ne 20) { exit 1 }\nexit 0\n",
    "function Limit([int]$n) { if ($n -gt 20) { return 20 }; return $n }\nif ((Limit 100) -ne 20 -or (Limit 4) -ne 4) { exit 1 }\nexit 0\n",
    "exit")

add("bat01", "batch", "A ready flag is the string ready.",
    "@echo off\nset VALUE=wrong\nif \"%VALUE%\"==\"ready\" exit /b 0\nexit /b 1\n",
    "@echo off\nset VALUE=ready\nif \"%VALUE%\"==\"ready\" exit /b 0\nexit /b 1\n",
    "exit")
add("bat02", "batch", "The limit is 20.",
    "@echo off\nset LIMIT=0\nif \"%LIMIT%\"==\"20\" exit /b 0\nexit /b 1\n",
    "@echo off\nset LIMIT=20\nif \"%LIMIT%\"==\"20\" exit /b 0\nexit /b 1\n",
    "exit")
add("bat03", "batch", "An empty name stays empty.",
    "@echo off\nset NAME=filled\nif \"%NAME%\"==\"\" exit /b 0\nexit /b 1\n",
    "@echo off\nset NAME=\nif \"%NAME%\"==\"\" exit /b 0\nexit /b 1\n",
    "exit")

add("sh01", "bash", "A ready flag is the string ready.",
    "value=wrong\nif [ \"$value\" = \"ready\" ]; then exit 0; fi\nexit 1\n",
    "value=ready\nif [ \"$value\" = \"ready\" ]; then exit 0; fi\nexit 1\n",
    "exit")
add("sh02", "bash", "The limit is 20.",
    "limit=0\nif [ \"$limit\" -eq 20 ]; then exit 0; fi\nexit 1\n",
    "limit=20\nif [ \"$limit\" -eq 20 ]; then exit 0; fi\nexit 1\n",
    "exit")
add("sh03", "bash", "An empty name stays empty.",
    "name=filled\nif [ -z \"$name\" ]; then exit 0; fi\nexit 1\n",
    "name=\nif [ -z \"$name\" ]; then exit 0; fi\nexit 1\n",
    "exit")

add("pl01", "perl", "Sum 1 through n.",
    "my $total = 0;\nexit($total == 6 ? 0 : 1);\n",
    "my $total = 0;\nfor my $i (1..3) { $total += $i }\nexit($total == 6 ? 0 : 1);\n",
    "exit")
add("pl02", "perl", "An empty name is rejected.",
    "my $name = '';\nexit($name eq 'missing' ? 0 : 1);\n",
    "my $name = '';\n$name = 'missing' if $name eq '';\nexit($name eq 'missing' ? 0 : 1);\n",
    "exit")
add("pl03", "perl", "A limit above 20 is capped.",
    "my $n = 100;\nexit($n == 20 ? 0 : 1);\n",
    "my $n = 100;\n$n = 20 if $n > 20;\nexit($n == 20 ? 0 : 1);\n",
    "exit")

add("lua01", "lua", "Sum 1 through n.",
    "local total = 0\nif total == 6 then os.exit(0) else os.exit(1) end\n",
    "local total = 0\nfor i = 1, 3 do total = total + i end\nif total == 6 then os.exit(0) else os.exit(1) end\n",
    "exit")
add("lua02", "lua", "An empty name is rejected.",
    "local name = ''\nif name == 'missing' then os.exit(0) else os.exit(1) end\n",
    "local name = ''\nif name == '' then name = 'missing' end\nif name == 'missing' then os.exit(0) else os.exit(1) end\n",
    "exit")
add("lua03", "lua", "A limit above 20 is capped.",
    "local n = 100\nif n == 20 then os.exit(0) else os.exit(1) end\n",
    "local n = 100\nif n > 20 then n = 20 end\nif n == 20 then os.exit(0) else os.exit(1) end\n",
    "exit")

add("php01", "php", "Sum 1 through n.",
    "<?php\n$total = 0;\nexit($total === 6 ? 0 : 1);\n",
    "<?php\n$total = 0;\nfor ($i = 1; $i <= 3; $i++) { $total += $i; }\nexit($total === 6 ? 0 : 1);\n",
    "exit")
add("php02", "php", "An empty name is rejected.",
    "<?php\n$name = '';\nexit($name === 'missing' ? 0 : 1);\n",
    "<?php\n$name = '';\nif ($name === '') { $name = 'missing'; }\nexit($name === 'missing' ? 0 : 1);\n",
    "exit")
add("php03", "php", "A limit above 20 is capped.",
    "<?php\n$n = 100;\nexit($n === 20 ? 0 : 1);\n",
    "<?php\n$n = 100;\nif ($n > 20) { $n = 20; }\nexit($n === 20 ? 0 : 1);\n",
    "exit")

add("json01", "json", "The limit is 20.",
    "{\"limit\": 0}\n", "{\"limit\": 20}\n", "markup:limit=20")
add("json02", "json", "A name is present.",
    "{\"name\": \"\"}\n", "{\"name\": \"rates\"}\n", "markup:name=rates")
add("yml01", "yaml", "The limit is 20.",
    "limit: 0\n", "limit: 20\n", "markup:limit=20")
add("yml02", "yaml", "The job name is rates.",
    "job: other\n", "job: rates\n", "markup:job=rates")
add("toml01", "toml", "The limit is 20.",
    "limit = 0\n", "limit = 20\n", "markup:limit=20")
add("toml02", "toml", "The package name is rateskit.",
    "name = \"other\"\n", "name = \"rateskit\"\n", "markup:name=rateskit")
add("env01", "env", "The limit is 20.",
    "LIMIT=0\n", "LIMIT=20\n", "markup:LIMIT=20")
add("env02", "env", "The mode is local.",
    "MODE=remote\n", "MODE=local\n", "markup:MODE=local")
add("html01", "html", "A save button has a type.",
    "<button>Save</button>\n", "<button type=\"submit\">Save</button>\n", "markup:type=\"submit\"")
add("html02", "html", "An image has alt text.",
    "<img src=\"a.png\">\n", "<img src=\"a.png\" alt=\"portrait\">\n", "markup:alt=\"portrait\"")

Path(__file__).with_name("subsets.json").write_text(json.dumps(rows, indent=2) + "\n", encoding="utf-8")
print(len(rows))
