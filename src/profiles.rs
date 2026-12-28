//! Discovery and low-confidence declaration extraction. Never grants execution permission.
use crate::{util, Result, SgError};
use regex::Regex;
use serde_json::{json, Value};
use std::{path::Path, sync::LazyLock};

pub struct Profile {
    pub language: &'static str,
    pub runtime: &'static str,
    pub manifest: &'static str,
    pub command: &'static str,
    pub sample: &'static str,
    pub pattern: &'static str,
}
macro_rules! rows{
    ($(($lang:literal,$runtime:literal,$manifest:literal,$cmd:literal,$sample:literal,$pattern:literal)),+ $(,)?)=>{
        pub const LANGUAGES:&[Profile]=&[$(Profile{language:$lang,runtime:$runtime,manifest:$manifest,command:$cmd,sample:$sample,pattern:$pattern}),+];
    };
}
rows![
    (
        "javascript",
        "node",
        "package.json",
        "node --test",
        "js",
        r"^(?:export\s+)?(?:async\s+)?(?:function|class|const|let)\s+([\w$]+)"
    ),
    (
        "python",
        "python",
        "pyproject.toml",
        "python -m unittest discover",
        "py",
        r"^(?:async\s+)?(?:def|class)\s+(\w+)"
    ),
    (
        "typescript",
        "tsc",
        "tsconfig.json",
        "tsc --noEmit",
        "ts",
        r"^(?:export\s+)?(?:async\s+)?(?:function|class|const|interface|type)\s+([\w$]+)"
    ),
    (
        "java",
        "javac",
        "pom.xml",
        "mvn test",
        "java",
        r"^(?:[\w<>\[\]]+\s+)+(\w+)\s*\("
    ),
    (
        "csharp",
        "dotnet",
        "*.csproj",
        "dotnet test",
        "cs",
        r"^(?:[\w<>\[\]?]+\s+)+(\w+)\s*\("
    ),
    (
        "cpp",
        "g++",
        "CMakeLists.txt",
        "ctest --output-on-failure",
        "cpp",
        r"^(?:[\w:<>&*]+\s+)+(\w+)\s*\("
    ),
    (
        "c",
        "gcc",
        "CMakeLists.txt",
        "ctest --output-on-failure",
        "c",
        r"^(?:[\w*]+\s+)+\**(\w+)\s*\("
    ),
    (
        "rust",
        "cargo",
        "Cargo.toml",
        "cargo test --offline",
        "rs",
        r"^(?:pub\s+)?(?:async\s+)?fn\s+(\w+)"
    ),
    (
        "php",
        "php",
        "composer.json",
        "phpunit",
        "php",
        r"^(?:public\s+)?(?:static\s+)?function\s+(\w+)"
    ),
    (
        "go",
        "go",
        "go.mod",
        "go test -json -count=1 ./...",
        "go",
        r"^func\s+(?:\([^)]*\)\s*)?(\w+)"
    ),
    (
        "kotlin",
        "kotlinc",
        "build.gradle.kts",
        "gradle test",
        "kt",
        r"^(?:suspend\s+)?fun\s+(\w+)"
    ),
    (
        "lua",
        "lua",
        ".busted",
        "busted",
        "lua",
        r"^(?:local\s+)?function\s+([\w.:]+)"
    ),
    (
        "assembly",
        "nasm",
        "Makefile",
        "make test",
        "asm",
        r"^([a-zA-Z_.$][\w.$]*):"
    ),
    (
        "swift",
        "swift",
        "Package.swift",
        "swift test",
        "swift",
        r"^(?:public\s+)?func\s+(\w+)"
    ),
    (
        "ruby",
        "ruby",
        "Gemfile",
        "bundle exec rspec",
        "rb",
        r"^def\s+([\w.?!]+)"
    ),
    (
        "dart",
        "dart",
        "pubspec.yaml",
        "dart test --reporter json",
        "dart",
        r"^(?:[\w<>?]+\s+)+(\w+)\s*\("
    ),
    (
        "r",
        "Rscript",
        "DESCRIPTION",
        "Rscript tests/testthat.R",
        "R",
        r"^([\w.]+)\s*(?:<-|=)\s*function\s*\("
    ),
    (
        "nix",
        "nix",
        "flake.nix",
        "nix flake check --offline",
        "nix",
        r"^(?:let\s+)?([\w-]+)\s*="
    ),
    (
        "gdscript",
        "godot",
        "project.godot",
        "godot --headless -s addons/gut/gut_cmdln.gd -gexit",
        "gd",
        r"^(?:static\s+)?(?:func|signal|class_name)\s+(\w+)"
    ),
    (
        "vbnet",
        "dotnet",
        "*.vbproj",
        "dotnet test",
        "vb",
        r"(?i)^(?:(?:public|private|friend|shared|async|protected)\s+)*(?:function|sub|module|class)\s+(\w+)"
    ),
    (
        "vba",
        "excel",
        "*.xlsm",
        "",
        "bas",
        r"(?i)^(?:(?:public|private|static)\s+)*(?:function|sub|property\s+get)\s+(\w+)"
    ),
    (
        "groovy",
        "groovy",
        "build.gradle",
        "gradle test",
        "groovy",
        r"^(?:def|void)\s+(\w+)"
    ),
    (
        "perl",
        "perl",
        "Makefile.PL",
        "prove -vlr t",
        "pl",
        r"^(?:sub|package)\s+([\w:]+)"
    ),
    (
        "matlab",
        "matlab",
        "*.prj",
        "matlab -batch assertSuccess(runtests)",
        "m",
        r"^function\s+(?:(?:\[[^\]]*\]|\w+)\s*=\s*)?(\w+)"
    ),
    (
        "zig",
        "zig",
        "build.zig",
        "zig build test",
        "zig",
        r"^(?:pub\s+)?fn\s+(\w+)"
    ),
    (
        "lisp",
        "sbcl",
        "*.asd",
        "",
        "lisp",
        r"(?i)^\((?:defun|defmacro|defclass|defmethod)\s+([^\s()]+)"
    ),
    (
        "elixir",
        "mix",
        "mix.exs",
        "mix test",
        "ex",
        r"^(?:def|defp|defmodule)\s+([\w.?!]+)"
    ),
    (
        "objective-c",
        "clang",
        "*.xcodeproj",
        "xcodebuild test",
        "m",
        r"^(?:[-+]\s*\([^)]+\)\s*|@(?:interface|implementation)\s+)(\w+)"
    ),
    (
        "haskell",
        "ghc",
        "*.cabal",
        "cabal test",
        "hs",
        r"^([\w']+)\s*::"
    ),
    (
        "scala",
        "scala",
        "build.sbt",
        "sbt test",
        "scala",
        r"^(?:override\s+)?def\s+(\w+)"
    ),
    (
        "powershell",
        "pwsh",
        "*.psd1",
        "",
        "ps1",
        r"(?i)^(?:function|filter|class)\s+([\w-]+)"
    ),
    ("batch", "cmd", "", "", "cmd", r"^:([\w-]+)"),
    (
        "bash",
        "bash",
        "",
        "",
        "bash",
        r"^(?:function\s+)?([\w-]+)\s*\(\)"
    ),
    ("sh", "sh", "", "", "sh", r"^([\w-]+)\s*\(\)"),
    (
        "zsh",
        "zsh",
        "",
        "",
        "zsh",
        r"^(?:function\s+)?([\w-]+)\s*\(\)"
    ),
    ("fish", "fish", "", "", "fish", r"^function\s+([\w-]+)"),
    ("css", "", "", "", "css", r"^([.#][\w-]+)\s*[{,:]"),
    (
        "html",
        "",
        "",
        "",
        "html",
        r#"(?i)^<[^>]*\sid\s*=\s*["']([^"']+)"#
    ),
    (
        "terraform",
        "terraform",
        "*.tf",
        "terraform validate",
        "tf",
        r#"^(?:resource|data|variable|module|output)\s+"([^"]+)"#
    ),
];

pub fn name(language: &str, line: &str) -> Option<String> {
    static RULES: LazyLock<Vec<Regex>> = LazyLock::new(|| {
        LANGUAGES
            .iter()
            .map(|r| Regex::new(r.pattern).expect("profile declaration regex"))
            .collect()
    });
    let idx = LANGUAGES.iter().position(|r| r.language == language)?;
    if [
        "return ", "throw ", "new ", "if ", "while ", "for ", "else ", "switch ",
    ]
    .iter()
    .any(|s| line.starts_with(s))
    {
        return None;
    }
    Some(RULES[idx].captures(line)?[1].to_owned())
}
const FRAMEWORKS: [(&str, &str, &str); 5] = [
    (
        "react",
        "package.json",
        "Test effect cleanup on remount and stable list keys.",
    ),
    (
        "nextjs",
        "package.json",
        "Check server/client boundaries, route handlers and cache invalidation.",
    ),
    (
        "fastapi",
        "requirements.txt",
        "Check async routes for blocking work. Test request validation and dependency overrides.",
    ),
    (
        "godot",
        "project.godot",
        "Check node paths on scene reload and motion in _physics_process.",
    ),
    (
        "unity",
        "ProjectSettings/ProjectVersion.txt",
        "Check prefab references, callback pairs and FixedUpdate physics.",
    ),
];

fn detected(root: &Path, name: &str, marker: &str) -> Option<&'static str> {
    let read =
        |file: &str| util::read_bytes_limited(&util::resolve_inside(root, file).ok()?, 262144).ok();
    match name {
        "react" | "nextjs" => {
            let v: Value = serde_json::from_slice(&read(marker)?).ok()?;
            let key = if name == "nextjs" { "next" } else { "react" };
            ["dependencies", "devDependencies", "peerDependencies"]
                .iter()
                .any(|k| v[k][key].is_string())
                .then_some("package.json")
        }
        "fastapi" => {
            let matches = |s: &str| {
                s.trim()
                    .split(|c: char| !c.is_alphanumeric() && c != '-' && c != '_')
                    .next()
                    .is_some_and(|p| p.eq_ignore_ascii_case("fastapi"))
            };
            if read(marker).is_some_and(|b| String::from_utf8_lossy(&b).lines().any(matches)) {
                return Some("requirements.txt");
            }
            let v: toml::Value =
                toml::from_str(std::str::from_utf8(&read("pyproject.toml")?).ok()?).ok()?;
            (v.get("project")
                .and_then(|p| p.get("dependencies"))
                .and_then(|d| d.as_array())
                .is_some_and(|xs| xs.iter().filter_map(|x| x.as_str()).any(matches))
                || v.get("tool")
                    .and_then(|p| p.get("poetry"))
                    .and_then(|p| p.get("dependencies"))
                    .and_then(|d| d.get("fastapi"))
                    .is_some())
            .then_some("pyproject.toml")
        }
        "godot" => util::resolve_inside(root, marker)
            .ok()?
            .is_file()
            .then_some("project.godot"),
        "unity" => util::resolve_inside(root, marker)
            .ok()?
            .is_file()
            .then_some("ProjectSettings/ProjectVersion.txt"),
        _ => None,
    }
}

pub fn frameworks(root: &Path) -> Vec<&'static str> {
    FRAMEWORKS
        .iter()
        .filter_map(|(name, marker, _)| detected(root, name, marker).map(|_| *name))
        .collect()
}

pub fn describe(root: &Path, lang: &str) -> Result<Value> {
    if let Some((name, marker, advice)) = FRAMEWORKS.iter().find(|row| row.0 == lang) {
        let file = detected(root, name, marker);
        let (paths, checks): (&[&str], &[&str]) = match *name {
            "nextjs" => (
                &[
                    "next.config.js",
                    "next.config.mjs",
                    "next.config.ts",
                    "app/layout.tsx",
                    "src/app/layout.tsx",
                    "pages/_app.tsx",
                ],
                &[
                    "server and client imports",
                    "dynamic route parameters",
                    "cache revalidation",
                ],
            ),
            "react" => (
                &[
                    "src/main.tsx",
                    "src/main.jsx",
                    "src/App.tsx",
                    "src/App.jsx",
                    "vite.config.ts",
                    "vite.config.js",
                ],
                &[
                    "effect teardown on remount",
                    "stable keys after reorder",
                    "async cancellation",
                ],
            ),
            "fastapi" => (
                &[
                    "main.py",
                    "app/main.py",
                    "src/main.py",
                    "tests/conftest.py",
                    "alembic.ini",
                ],
                &["route validation errors", "lifespan shutdown", "async I/O"],
            ),
            "godot" => (
                &[
                    "project.godot",
                    "main.tscn",
                    "scenes/main.tscn",
                    "export_presets.cfg",
                ],
                &[
                    "signal disconnects",
                    "scene path resolution",
                    "physics tick movement",
                ],
            ),
            _ => (
                &[
                    "Packages/manifest.json",
                    "ProjectSettings/EditorBuildSettings.asset",
                    "ProjectSettings/TagManager.asset",
                    "ProjectSettings/Physics2DSettings.asset",
                ],
                &[
                    "serialized references",
                    "listener removal",
                    "physics tick movement",
                ],
            ),
        };
        let files: Vec<_> = paths
            .iter()
            .filter(|p| util::resolve_inside(root, p).is_ok_and(|path| path.is_file()))
            .collect();
        return Ok(
            json!({"files":files,"checks":checks,"framework":name,"manifest":file.unwrap_or(marker),"detected":file.is_some(),"review":advice,"native_status":"UNVERIFIED"}),
        );
    }
    let p = LANGUAGES
        .iter()
        .find(|p| p.language == lang)
        .ok_or_else(|| {
            SgError::fail(
                "profile",
                "Unknown profile. Use a language or react, nextjs, fastapi, godot or unity.",
            )
        })?;
    let found = !p.runtime.is_empty() && util::which_from_path(p.runtime).is_some();
    let manifest = if p.manifest.is_empty() {
        false
    } else if let Some(suffix) = p.manifest.strip_prefix('*') {
        root.read_dir()?
            .flatten()
            .any(|e| e.file_name().to_string_lossy().ends_with(suffix))
    } else {
        root.join(p.manifest).is_file()
    };
    Ok(
        json!({"language":lang,"runtime":p.runtime,"installed":found,"manifest":p.manifest,"detected":manifest,
        "suggested_argv":p.command.split_whitespace().collect::<Vec<_>>(),"native_status":"UNVERIFIED","analysis":crate::parse::tier_of(lang)}),
    )
}
pub fn report(root: &Path) -> Value {
    json!({"schema":1,"target":format!("{}-{}",std::env::consts::OS,std::env::consts::ARCH),
        "profiles":LANGUAGES.iter().map(|r|describe(root,r.language).unwrap_or_else(|_|json!({"language":r.language,"native_status":"UNVERIFIED"}))).collect::<Vec<_>>(),
        "frameworks":frameworks(root),"sql":crate::syntax::DIALECTS})
}
