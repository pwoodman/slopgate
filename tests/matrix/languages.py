"""Boundary regression through the real interpreter or compiler, with guarded MCP repairs.

This is one shared conformance contract. It is not 30 independent product bugs.
"""

from functools import partial
import os
import platform
import re
from core import checked, replace, run, tool, verify

# File, program, build argv, launch argv. No downloaded project is ever executed.
CASES = {
    "javascript": (
        "price.js",
        "function fee(x){return x>50 ? 0 : 7} console.log([49,50,51].map(fee).join(','))",
        [],
        ["node", "price.js"],
    ),
    "python": (
        "price.py",
        "def fee(x): return 0 if x>50 else 7\nprint(','.join(map(str,map(fee,[49,50,51]))))",
        [],
        ["python", "-I", "price.py"],
    ),
    "typescript": (
        "price.ts",
        "function fee(x:number):number{return x>50 ? 0 : 7} console.log([49,50,51].map(fee).join(','))",
        ["tsc", "--strict", "--skipLibCheck", "price.ts"],
        ["node", "price.js"],
    ),
    "java": (
        "Price.java",
        'class Price {static int fee(int x){return x>50?0:7;}public static void main(String[] a){System.out.println(fee(49)+","+fee(50)+","+fee(51));}}',
        ["javac", "Price.java"],
        ["java", "Price"],
    ),
    "csharp": (
        "Price.cs",
        'using System; class Price {static int Fee(int x){return x>50?0:7;}static void Main(){Console.WriteLine($"{Fee(49)},{Fee(50)},{Fee(51)}");}}',
        ["dotnet", "build", "-v:q", "--nologo"],
        ["dotnet", "bin/Debug/net8.0/Price.dll"],
    ),
    "cpp": (
        "price.cpp",
        '#include <iostream>\nint fee(int x){return x>50?0:7;}\nint main(){std::cout<<fee(49)<<","<<fee(50)<<","<<fee(51);}',
        ["g++", "price.cpp", "-o", "price.exe"],
        ["./price.exe"],
    ),
    "c": (
        "price.c",
        '#include <stdio.h>\nint fee(int x){return x>50?0:7;}\nint main(void){printf("%d,%d,%d",fee(49),fee(50),fee(51));}',
        ["gcc", "price.c", "-o", "price.exe"],
        ["./price.exe"],
    ),
    "rust": (
        "price.rs",
        'fn fee(x:i32)->i32{if x>50{0}else{7}}\nfn main(){println!("{},{},{}",fee(49),fee(50),fee(51));}',
        ["rustc", "price.rs", "-o", "price.exe"],
        ["./price.exe"],
    ),
    "php": (
        "price.php",
        "<?php function fee($x){return $x>50?0:7;} echo join(',',array_map('fee',[49,50,51]));",
        [],
        ["php", "price.php"],
    ),
    "go": (
        "price.go",
        'package main\nimport "fmt"\nfunc fee(x int) int { if x>50 {return 0};return 7 }\nfunc main(){fmt.Printf("%d,%d,%d",fee(49),fee(50),fee(51))}',
        ["go", "build", "-o", "price.exe", "price.go"],
        ["./price.exe"],
    ),
    "kotlin": (
        "Price.kt",
        'fun fee(x:Int)=if (x>50) 0 else 7\nfun main(){println(listOf(49,50,51).map(::fee).joinToString(","))}',
        ["kotlinc", "Price.kt", "-include-runtime", "-d", "Price.jar"],
        ["java", "-jar", "Price.jar"],
    ),
    "lua": (
        "price.lua",
        "function fee(x) return x>50 and 0 or 7 end\nprint(table.concat({fee(49),fee(50),fee(51)},','))",
        [],
        ["lua", "price.lua"],
    ),
    "assembly": (
        "price.asm",
        "global fee\nsection .text\nfee:\n cmp ecx, 50\n jg free\n mov eax,7\n ret\nfree:\n xor eax,eax\n ret\n",
        ["nasm", "-f", "win64", "price.asm", "-o", "price.obj"],
        ["./price.exe"],
    ),
    "swift": (
        "price.swift",
        'func fee(_ x: Int) -> Int { x>50 ? 0 : 7 }\nprint([49,50,51].map{String(fee($0))}.joined(separator:","))',
        [],
        ["swift", "price.swift"],
    ),
    "ruby": (
        "price.rb",
        "def fee(x)\n x>50 ? 0 : 7\nend\nputs [49,50,51].map{|x| fee(x)}.join(',')",
        [],
        ["ruby", "price.rb"],
    ),
    "dart": (
        "price.dart",
        "int fee(int x)=>x>50 ? 0 : 7;\nvoid main(){print([49,50,51].map(fee).join(','));}",
        [],
        ["dart", "price.dart"],
    ),
    "r": (
        "price.R",
        "fee <- function(x) ifelse(x>50,0,7)\ncat(fee(c(49,50,51)),sep=',')",
        [],
        ["Rscript", "--vanilla", "price.R"],
    ),
    "nix": (
        "price.nix",
        'let fee = x: if x>50 then 0 else 7; in builtins.concatStringsSep "," (map (x: toString (fee x)) [49 50 51])',
        [],
        [
            "nix",
            "--extra-experimental-features",
            "nix-command",
            "eval",
            "--store",
            "dummy://",
            "--offline",
            "--raw",
            "--file",
            "price.nix",
        ],
    ),
    "gdscript": (
        "price.gd",
        'extends SceneTree\nfunc fee(x): return 0 if x>50 else 7\nfunc _init():\n    print("%s,%s,%s" % [fee(49),fee(50),fee(51)])\n    quit()',
        [],
        ["godot", "--headless", "--script", "price.gd"],
    ),
    "vbnet": (
        "Price.vb",
        'Module Price\n Function Fee(x As Integer) As Integer\n Return If(x>50,0,7)\n End Function\n Sub Main()\n Console.WriteLine($"{Fee(49)},{Fee(50)},{Fee(51)}")\n End Sub\nEnd Module',
        ["dotnet", "build", "-v:q", "--nologo"],
        ["dotnet", "bin/Debug/net8.0/Price.dll"],
    ),
    "vba": (
        "Price.bas",
        "Public Function Fee(x As Long) As Long\nIf x>50 Then Fee = 0 Else Fee = 7\nEnd Function",
        [],
        [],
    ),
    "groovy": (
        "price.groovy",
        "def fee(x){x>50 ? 0 : 7}\nprintln([49,50,51].collect{fee(it)}.join(','))",
        [],
        ["groovy", "price.groovy"],
    ),
    "perl": (
        "price.pl",
        "sub fee {my $x=shift;return $x>50 ? 0 : 7;}\nprint join(',',map {fee($_)} (49,50,51));",
        [],
        ["perl", "price.pl"],
    ),
    "matlab": (
        "price.m",
        "fprintf('%d,%d,%d',fee(49),fee(50),fee(51))\nfunction y=fee(x)\n y=7*~(x>50);\nend",
        [],
        ["matlab", "-batch", "price"],
    ),
    "zig": (
        "price.zig",
        'const std = @import("std");\nfn fee(x: i32) i32 { return if (x>50) 0 else 7; }\npub fn main() void {std.debug.print("{d},{d},{d}", .{fee(49),fee(50),fee(51)});}',
        ["zig", "build-exe", "price.zig", "-femit-bin=price.exe"],
        ["./price.exe"],
    ),
    "lisp": (
        "price.lisp",
        '(defun fee (x) (if (> x 50) 0 7))\n(format t "~d,~d,~d" (fee 49) (fee 50) (fee 51))',
        [],
        ["sbcl", "--script", "price.lisp"],
    ),
    "elixir": (
        "price.exs",
        'defmodule Price do\n def fee(x), do: if(x>50, do: 0, else: 7)\nend\nIO.puts(Enum.map_join([49,50,51],",",&Price.fee/1))',
        [],
        ["elixir", "price.exs"],
    ),
    "objective-c": (
        "price.m",
        '#import <Foundation/Foundation.h>\n@interface Price:NSObject\n+(int)fee:(int)x;\n@end\n@implementation Price\n+(int)fee:(int)x{return x>50?0:7;}\n@end\nint main(){printf("%d,%d,%d",[Price fee:49],[Price fee:50],[Price fee:51]);}',
        ["clang", "-framework", "Foundation", "price.m", "-o", "price.exe"],
        ["./price.exe"],
    ),
    "haskell": (
        "Price.hs",
        'import Data.List (intercalate)\nfee :: Int -> Int\nfee x = if x>50 then 0 else 7\nmain = putStrLn $ intercalate "," $ map (show . fee) [49,50,51]',
        [],
        ["runghc", "Price.hs"],
    ),
    "scala": (
        "Price.scala",
        'object Price extends App { def fee(x:Int):Int=if(x>50) 0 else 7; println(List(49,50,51).map(fee).mkString(",")) }',
        ["scalac", "Price.scala"],
        ["scala", "Price"],
    ),
}


def exercise(root, name):
    file, source, build, launch = CASES[name]
    old, new = ">50", ">=50"
    if name == "gdscript":
        (root / "project.godot").write_text(
            'config_version=5\n[application]\nconfig/name="Local matrix"\n'
        )
    if name == "vba":
        raise NotImplementedError("requires isolated Office workbook worker")
    if name == "objective-c" and platform.system() != "Darwin":
        raise NotImplementedError("requires Apple Foundation SDK")
    if name == "lisp":
        old, new = "(> x 50)", "(>= x 50)"
    if name == "assembly":
        if platform.machine().lower() not in ("x86_64", "amd64"):
            raise NotImplementedError("requires x86-64 ABI worker")
        old, new = "jg free", "jge free"
        if os.name != "nt":
            source = source.replace("ecx", "edi")
            build = [*build[:2], "elf64", *build[3:]]
            if platform.system() == "Darwin":
                build[2] = "macho64"
                source = source.replace("global fee", "global _fee").replace(
                    "\nfee:", "\n_fee:"
                )
        (root / "driver.c").write_text(
            '#include <stdio.h>\nextern int fee(int); int main(void){printf("%d,%d,%d",fee(49),fee(50),fee(51));}'
        )
    if name in ("csharp", "vbnet"):
        (root / ("Price.csproj" if name == "csharp" else "Price.vbproj")).write_text(
            '<Project Sdk="Microsoft.NET.Sdk"><PropertyGroup><OutputType>Exe</OutputType><TargetFramework>net8.0</TargetFramework></PropertyGroup></Project>'
        )
        (root / "NuGet.Config").write_text(
            "<configuration><packageSources><clear /></packageSources></configuration>"
        )
    if name in ("scala", "kotlin", "groovy") and not tool((build or launch)[0]):
        import jvm

        build, launch = jvm.worker(name, file)
    runtime = (build or launch)[0]
    if not tool(runtime):
        raise FileNotFoundError(runtime)
    arg = {
        "java": "-version",
        "javac": "-version",
        "lua": "-v",
        "perl": "-v",
        "php": "-v",
        "nasm": "-v",
        "zig": "version",
        "go": "version",
    }.get(runtime, "--version")
    version = run(root, [runtime, arg], timeout=12)
    version_string = (version.stdout or version.stderr).strip().splitlines()

    def execute():
        if build:
            checked(root, build, timeout=90)
        if name == "assembly":
            checked(root, ["gcc", "driver.c", "price.obj", "-o", "price.exe"])
        argv = launch if not launch[0].startswith("./") else [str(root / launch[0])]
        if name == "haskell" and "archives" in tool("runghc"):
            from pathlib import Path

            base = Path(tool("runghc")).parents[1]
            # GHC 9.6 passes a quoted absolute path incorrectly to Clang in a spaced root.
            return checked(
                base,
                [
                    str(base / "bin/ghc.exe"),
                    "-Blib",
                    "-ignore-dot-ghci",
                    str(root / file),
                    "-e",
                    "main",
                ],
                timeout=90,
            )
        if name == "zig":
            result = run(root, argv)
            verify(result.returncode == 0, "zig execution failed")
            return result.stderr.strip()
        result = checked(root, argv, timeout=90)
        if name == "gdscript":
            matches = [
                line
                for line in result.splitlines()
                if re.fullmatch("[0-9]+,[0-9]+,[0-9]+", line)
            ]
            verify(len(matches) == 1, "expected one Godot output line")
            return matches[0]
        return result

    (root / file).write_text(source + "\n", encoding="utf8")
    before = execute()
    verify(before == "7,7,0", f"starter behaved unexpectedly {before[:80]}")
    replace(root, file, old, new)
    after = execute()
    verify(after == "7,0,0", f"boundary repair failed {after[:80]}")
    return dict(
        runtime=runtime,
        version=version_string[0][:120]
        if version.returncode == 0 and version_string
        else None,
        before=before,
        after=after,
    )


def jobs():
    return [("language", n, partial(exercise, name=n)) for n in CASES]
