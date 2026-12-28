use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Symbol {
    pub name: String,
    pub kind: String,
    pub signature: String,
    pub docs: String,
    pub generics: Vec<String>,
    pub exported: bool,
    pub start_line: u32,
    pub end_line: u32,
    pub start_byte: u32,
    pub end_byte: u32,
    pub confidence: String,
    pub method: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Import {
    pub path: String,
    pub names: Vec<String>,
    pub line: u32,
    pub dynamic: bool,
    pub kind: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Conventions {
    pub indent: String,
    pub naming: String,
    pub newlines: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParseOut {
    pub language: String,
    pub tier: String,
    pub symbols: Vec<Symbol>,
    pub imports: Vec<Import>,
    pub exports: Vec<String>,
    pub conventions: Conventions,
    pub notes: Vec<String>,
}

pub fn language_of(path: &Path) -> Option<&'static str> {
    let name = path.file_name()?.to_str()?.to_ascii_lowercase();
    if name.ends_with(".d.ts") {
        return Some("typescript");
    }
    if name == ".env" || name.starts_with(".env.") {
        return Some("env");
    }
    match path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
    {
        Some(ext) => Some(match ext.as_str() {
            "rs" => "rust",
            "py" | "pyi" | "pyw" => "python",
            "asm" | "s" | "nasm" => "assembly",
            "nix" => "nix",
            "gd" => "gdscript",
            "vb" => "vbnet",
            "bas" | "cls" | "frm" => "vba",
            "lisp" | "lsp" | "asd" | "cl" => "lisp",
            "tf" | "tfvars" => "terraform",
            "vue" | "svelte" => "html",
            "scss" | "sass" | "less" => "css",
            "svg" => "xml",
            "regex" | "regexp" => "regex",
            "psql" | "tsql" | "sqlplus" | "plsql" => "sql",
            "ts" | "tsx" | "mts" | "cts" => "typescript",
            "js" | "jsx" | "mjs" | "cjs" => "javascript",
            "go" => "go",
            "java" => "java",
            "c" | "h" => "c",
            "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx" | "ipp" | "tpp" => "cpp",
            "cs" => "csharp",
            "rb" => "ruby",
            "php" => "php",
            "sh" | "bash" => "bash",
            "zsh" => "zsh",
            "fish" => "fish",
            "kt" | "kts" => "kotlin",
            "swift" => "swift",
            "scala" => "scala",
            "dart" => "dart",
            "lua" => "lua",
            "html" | "htm" => "html",
            "css" => "css",
            "ps1" | "psm1" | "psd1" => "powershell",
            "bat" | "cmd" => "batch",
            "yml" | "yaml" => "yaml",
            "toml" => "toml",
            "json" => "json",
            "jsonc" => "jsonc",
            "csv" => "csv",
            "xml" => "xml",
            "ini" => "ini",
            "env" => "env",
            "sql" => "sql",
            "ex" | "exs" => "elixir",
            "hs" => "haskell",
            "zig" => "zig",
            "r" => "r",
            "pl" | "pm" => "perl",
            "groovy" | "gradle" => "groovy",
            "m" | "mm" => "objective-c",
            "sol" => "solidity",
            "jl" => "julia",
            "clj" | "cljs" => "clojure",
            "fs" | "fsx" => "fsharp",
            "proto" => "protobuf",
            "graphql" | "gql" => "graphql",
            "wsdl" => "wsdl",
            "xsd" => "xsd",
            _ => return None,
        }),
        None if name == "dockerfile" => Some("docker"),
        None => None,
    }
}

pub fn tier_of(language: &str) -> &'static str {
    if crate::grammar::supports(language) {
        "syntax"
    } else {
        "structural"
    }
}

// Shared headers often wrap a C API in #ifdef __cplusplus. That guard and
// extern "C" alone are not enough to treat a header as C++.
fn header_language(source: &str) -> &'static str {
    let bytes = source.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if is_line_comment(bytes, i, "c") {
            i = skip_line(bytes, i);
        } else if is_block_comment(bytes, i, "c") {
            i = skip_block_comment(bytes, i + 2);
        } else if let Some(end) = skip_string(bytes, i, "c") {
            i = end;
        } else if bytes[i] == b'@'
            && ["@interface", "@protocol", "@implementation", "@class"]
                .iter()
                .any(|word| keyword_word(bytes, i, word))
        {
            return "objective-c";
        } else if is_ident(bytes[i]) {
            let start = i;
            while i < bytes.len() && is_ident(bytes[i]) {
                i += 1;
            }
            let token = &bytes[start..i];
            let mut next = i;
            while next < bytes.len() && bytes[next].is_ascii_whitespace() {
                next += 1;
            }
            let rest = &bytes[next..];
            let named = rest
                .first()
                .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_');
            if match token {
                b"namespace" => named || rest.starts_with(b"{"),
                b"class" => named,
                b"template" => rest.starts_with(b"<"),
                b"std" => rest.starts_with(b"::"),
                _ => false,
            } {
                return "cpp";
            }
        } else {
            i += 1;
        }
    }
    "c"
}

pub fn detect(path: &Path, source: &str) -> &'static str {
    let detected = language_of(path).unwrap_or("text");
    match detected {
        "c" if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("h")) =>
        {
            header_language(source)
        }
        "objective-c"
            if path.extension().is_some_and(|e| e == "m")
                && source.lines().any(|l| {
                    ["function ", "classdef ", "%"]
                        .iter()
                        .any(|p| l.trim_start().starts_with(p))
                })
                && !source.contains("@implementation") =>
        {
            "matlab"
        }
        "bash"
            if source
                .lines()
                .next()
                .is_some_and(|s| s.starts_with("#!") && s.ends_with("/sh")) =>
        {
            "sh"
        }
        "text" if source.starts_with("#!") => match source
            .lines()
            .next()
            .unwrap_or("")
            .rsplit(['/', ' '])
            .next()
            .unwrap_or("")
        {
            "python" | "python3" => "python",
            "bash" => "bash",
            "sh" => "sh",
            "zsh" => "zsh",
            "fish" => "fish",
            "node" => "javascript",
            "pwsh" => "powershell",
            _ => "text",
        },
        _ => detected,
    }
}

pub fn extract(path: &Path, source: &str) -> ParseOut {
    let language = detect(path, source).to_string();
    let mut out = match language.as_str() {
        "python" => extract_python(source),
        "ruby" | "elixir" | "lua" | "julia" => extract_end_block(source, &language),
        "assembly" | "nix" | "vbnet" | "vba" | "gdscript" | "matlab" | "lisp" | "r" | "perl"
        | "fish" | "terraform" | "haskell" | "clojure" | "fsharp" => {
            extract_lexical(source, &language)
        }
        "sql" => extract_sql(source),
        "protobuf" => extract_blocks(source, &language, &["message", "service", "enum", "rpc"]),
        "graphql" => extract_blocks(
            source,
            &language,
            &["type", "interface", "enum", "input", "schema"],
        ),
        "wsdl" | "xsd" => extract_xml(source, &language),
        "bash" | "sh" | "zsh" => attach_mentions(extract_bash(source), source),
        "powershell" | "batch" | "env" | "yaml" | "json" | "toml" | "html" | "css" | "xml"
        | "ini" => attach_mentions(extract_lexical(source, &language), source),
        "text" | "docker" => ParseOut::empty(&language),
        _ => extract_brace(source, &language),
    };
    out.language = language.clone();
    out.tier = tier_of(&language).to_string();
    out.conventions = conventions(source, &out.symbols);
    if out.symbols.is_empty()
        && source
            .lines()
            .any(|line| line.contains('(') || line.contains('{'))
        && language != "text"
    {
        let lexical = extract_lexical(source, &language);
        if !lexical.symbols.is_empty() {
            out.notes.push(
                "structural scan found no declarations; lexical fallback used and is not semantic"
                    .into(),
            );
            out.symbols = lexical.symbols;
            for import in lexical.imports {
                if !out
                    .imports
                    .iter()
                    .any(|existing| existing.path == import.path && existing.line == import.line)
                {
                    out.imports.push(import);
                }
            }
        }
    }
    if matches!(
        language.as_str(),
        "c" | "cpp"
            | "objective-c"
            | "java"
            | "csharp"
            | "dart"
            | "lua"
            | "kotlin"
            | "groovy"
            | "scala"
    ) {
        let mut seen: std::collections::BTreeSet<_> = out
            .symbols
            .iter()
            .map(|s| (s.start_line, s.name.clone()))
            .collect();
        for sym in extract_lexical(source, &language).symbols {
            if seen.insert((sym.start_line, sym.name.clone())) {
                out.symbols.push(sym);
            }
        }
        out.symbols.sort_by_key(|s| s.start_line);
    }
    if let Some(syntax) = crate::grammar::analyze(path, &language, source) {
        if !syntax.imports.is_empty() {
            let lines: std::collections::BTreeSet<_> =
                syntax.imports.iter().map(|i| i.line).collect();
            out.imports
                .retain(|i| i.dynamic || !lines.contains(&i.line));
            out.imports.extend(syntax.imports);
        }
        if !syntax.complete {
            out.notes
                .push("Syntax scan incomplete. Structural ranges only.".into());
        } else {
            if syntax.issue_count != 0 {
                let first = &syntax.issues[0];
                out.notes.push(format!(
                    "{} syntax issues. First at {} byte column {}.",
                    syntax.issue_count, first.line, first.column_byte
                ));
            }
            let mut known: std::collections::BTreeMap<_, _> = out
                .symbols
                .iter()
                .enumerate()
                .map(|(i, s)| ((s.start_line, s.name.clone()), i))
                .collect();
            for symbol in syntax.declarations {
                let key = (symbol.start_line, symbol.name.clone());
                if let Some(&idx) = known.get(&key) {
                    let prior = &mut out.symbols[idx];
                    if symbol.kind != "function_declarator" && symbol.confidence == "high" {
                        prior.start_byte = symbol.start_byte;
                        prior.end_byte = symbol.end_byte;
                        prior.end_line = symbol.end_line;
                        prior.method = symbol.method;
                    }
                } else {
                    known.insert(key, out.symbols.len());
                    out.symbols.push(symbol);
                }
            }
            out.symbols.sort_by_key(|s| s.start_byte);
        }
    }
    out.exports = out
        .symbols
        .iter()
        .filter(|sym| sym.exported)
        .map(|sym| sym.name.clone())
        .collect();
    out
}

impl ParseOut {
    fn empty(language: &str) -> Self {
        Self {
            language: language.into(),
            tier: tier_of(language).into(),
            symbols: Vec::new(),
            imports: Vec::new(),
            exports: Vec::new(),
            conventions: Conventions {
                indent: "unknown".into(),
                naming: "unknown".into(),
                newlines: "none".into(),
            },
            notes: Vec::new(),
        }
    }
}

struct Cur<'a> {
    src: &'a str,
}

impl<'a> Cur<'a> {
    fn new(src: &'a str) -> Self {
        Self { src }
    }
    fn line_of(&self, byte: usize) -> u32 {
        self.src[..byte.min(self.src.len())]
            .bytes()
            .filter(|b| *b == b'\n')
            .count() as u32
            + 1
    }
}

fn extract_brace(source: &str, language: &str) -> ParseOut {
    let bytes = source.as_bytes();
    let mut i = 0;
    let mut brace = 0i32;
    let mut symbols = Vec::new();
    let mut imports = Vec::new();
    let mut notes = Vec::new();
    while i < bytes.len() {
        if is_line_comment(bytes, i, language) {
            i = skip_line(bytes, i);
            continue;
        }
        if is_block_comment(bytes, i, language) {
            i = skip_block_comment(bytes, i + 2);
            continue;
        }
        if let Some(next) = skip_string(bytes, i, language) {
            i = next;
            continue;
        }
        match bytes[i] {
            b'{' => brace += 1,
            b'}' => brace -= 1,
            _ => {}
        }
        if dynamic_import_at(bytes, i, language) {
            let end = capture_paren(bytes, i);
            let text = &source[i..end.min(source.len())];
            imports.push(Import {
                path: between(text, '(', ')')
                    .trim_matches(|c| c == '"' || c == '\'' || c == '`')
                    .to_string(),
                names: vec!["*".into()],
                line: Cur::new(source).line_of(i),
                dynamic: true,
                kind: "import".into(),
            });
            notes.push("dynamic import edge is unresolved without a contract test".into());
            i = end.max(i + 1);
            continue;
        }
        let function_nested = brace == 1 && function_keyword(bytes, i, language);
        if (brace <= 0 || function_nested) && keyword_at(bytes, i, language) {
            let start = rewind_modifiers(bytes, i, language);
            let (sig_end, body_end, _terminated) = capture_sig_and_body(bytes, i);
            let signature = source[start..sig_end.min(source.len())].trim().to_string();
            if let Some(name) = declaration_name(language, &signature) {
                let docs = leading_docs(source, start);
                let generics = generics_of(&signature);
                let exported = is_exported(language, &signature, &name);
                let method = "structural";
                symbols.push(Symbol {
                    name,
                    kind: kind_of(&signature),
                    signature,
                    docs,
                    generics,
                    exported,
                    start_line: Cur::new(source).line_of(start),
                    end_line: Cur::new(source).line_of(body_end.saturating_sub(1)),
                    start_byte: start as u32,
                    end_byte: body_end as u32,
                    confidence: "high".into(),
                    method: method.into(),
                });
            }
            if let Some(import) = import_from(language, source, start, sig_end) {
                imports.push(import);
            }
            i = body_end.max(i + 1);
            continue;
        }
        i += 1;
    }
    let mut search = 0;
    while let Some(rel) = source[search..].find("import(") {
        let at = search + rel;
        if matches!(language, "javascript" | "typescript") {
            let end = capture_paren(bytes, at);
            let text = &source[at..end.min(source.len())];
            let path = between(text, '(', ')')
                .trim_matches(|c| c == '"' || c == '\'' || c == '`')
                .to_string();
            if !imports
                .iter()
                .any(|import| import.dynamic && import.path == path)
            {
                imports.push(Import {
                    path,
                    names: vec!["*".into()],
                    line: Cur::new(source).line_of(at),
                    dynamic: true,
                    kind: "import".into(),
                });
                notes.push("dynamic import edge is unresolved without a contract test".into());
            }
        }
        search = at + 7;
    }
    let mut out = ParseOut::empty(language);
    out.symbols = symbols;
    out.imports = imports;
    out.notes = notes;
    out
}

fn extract_python(source: &str) -> ParseOut {
    let mut symbols = Vec::new();
    let mut imports = Vec::new();
    let lines: Vec<&str> = source.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let raw = lines[i];
        let trimmed = raw.trim();
        if trimmed.starts_with('#') || trimmed.is_empty() {
            i += 1;
            continue;
        }
        let indent = raw.len() - raw.trim_start().len();
        if indent == 0
            && (trimmed.starts_with("def ")
                || trimmed.starts_with("async def ")
                || trimmed.starts_with("class "))
        {
            let start_line = i;
            let mut sig = String::from(trimmed);
            while !sig.trim_end().ends_with(':') && i + 1 < lines.len() {
                i += 1;
                sig.push('\n');
                sig.push_str(lines[i].trim());
            }
            let mut end = i;
            let mut j = i + 1;
            while j < lines.len() {
                let next = lines[j];
                if next.trim().is_empty() || next.trim().starts_with('#') {
                    j += 1;
                    continue;
                }
                let next_indent = next.len() - next.trim_start().len();
                if next_indent <= indent {
                    break;
                }
                end = j;
                j += 1;
            }
            let name = py_name(&sig);
            let docs = py_docs(&lines, start_line);
            symbols.push(Symbol {
                exported: !name.starts_with('_'),
                name,
                kind: if sig.contains("class ") {
                    "class"
                } else {
                    "fn"
                }
                .into(),
                generics: generics_of(&sig),
                signature: sig.trim().trim_end_matches(':').to_string(),
                docs,
                start_line: (start_line + 1) as u32,
                end_line: (end + 1) as u32,
                start_byte: 0,
                end_byte: 0,
                confidence: "high".into(),
                method: "structural".into(),
            });
            i = end + 1;
            continue;
        }
        if indent == 0 && (trimmed.starts_with("import ") || trimmed.starts_with("from ")) {
            imports.push(py_import(trimmed, (i + 1) as u32));
        }
        i += 1;
    }
    fill_bytes(source, symbols, imports, "python")
}

fn extract_bash(source: &str) -> ParseOut {
    let mut symbols = Vec::new();
    let lines: Vec<&str> = source.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let trimmed = lines[i].trim();
        let name = if let Some(rest) = trimmed.strip_prefix("function ") {
            rest.split(|c: char| c == '{' || c.is_whitespace())
                .next()
                .unwrap_or("")
                .to_string()
        } else if trimmed.contains("()") && trimmed.ends_with('{') {
            trimmed.split('(').next().unwrap_or("").trim().to_string()
        } else {
            String::new()
        };
        if !name.is_empty() && !name.starts_with('#') {
            let start = i;
            let mut end = i;
            let mut depth =
                lines[i].matches('{').count() as i32 - lines[i].matches('}').count() as i32;
            while depth > 0 && end + 1 < lines.len() {
                end += 1;
                depth += lines[end].matches('{').count() as i32;
                depth -= lines[end].matches('}').count() as i32;
            }
            symbols.push(Symbol {
                name,
                kind: "fn".into(),
                signature: lines[start].trim().to_string(),
                docs: String::new(),
                generics: vec![],
                exported: true,
                start_line: (start + 1) as u32,
                end_line: (end + 1) as u32,
                start_byte: 0,
                end_byte: 0,
                confidence: "high".into(),
                method: "structural".into(),
            });
            i = end + 1;
            continue;
        }
        i += 1;
    }
    let mut imports = Vec::new();
    for (idx, line) in source.lines().enumerate() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed
            .strip_prefix("source ")
            .or_else(|| trimmed.strip_prefix(". "))
        {
            imports.push(Import {
                path: rest.trim().to_string(),
                names: vec![],
                line: (idx + 1) as u32,
                dynamic: false,
                kind: "source".into(),
            });
        }
    }
    fill_bytes(source, symbols, imports, "bash")
}

fn attach_mentions(mut out: ParseOut, source: &str) -> ParseOut {
    for import in mentioned_repo_files(source) {
        if !out
            .imports
            .iter()
            .any(|existing| existing.path == import.path)
        {
            out.imports.push(import);
        }
    }
    out
}

fn mentioned_repo_files(source: &str) -> Vec<Import> {
    let mut imports: Vec<Import> = Vec::new();
    for (idx, line) in source.lines().enumerate() {
        for raw in line.split(|c: char| {
            c.is_whitespace()
                || matches!(
                    c,
                    '"' | '\'' | '`' | ',' | ';' | '(' | ')' | '[' | ']' | '{' | '}' | '='
                )
        }) {
            let token = raw.trim_matches(|c: char| matches!(c, ':' | ',' | '.'));
            if token.len() > 180 || token.contains("://") || token.contains("..") {
                continue;
            }
            let normalized = token.replace('\\', "/");
            if normalized.starts_with('/') || !normalized.contains('/') {
                continue;
            }
            if !has_source_extension(&normalized) {
                continue;
            }
            if imports.iter().any(|import| import.path == normalized) {
                continue;
            }
            imports.push(Import {
                path: normalized,
                names: vec![],
                line: (idx + 1) as u32,
                dynamic: false,
                kind: "mention".into(),
            });
        }
    }
    imports
}

fn has_source_extension(path: &str) -> bool {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let ext = name.rsplit_once('.').map(|(_, ext)| ext).unwrap_or("");
    matches!(
        ext,
        "py" | "js"
            | "ts"
            | "go"
            | "rs"
            | "java"
            | "cs"
            | "c"
            | "h"
            | "cpp"
            | "hpp"
            | "ps1"
            | "sh"
            | "bat"
            | "cmd"
            | "yml"
            | "yaml"
            | "json"
            | "toml"
            | "sql"
            | "html"
            | "php"
            | "pl"
            | "lua"
    )
}

fn extract_end_block(source: &str, language: &str) -> ParseOut {
    let mut symbols = Vec::new();
    let lines: Vec<&str> = source.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let trimmed = lines[i].trim();
        let starts = trimmed.starts_with("def ")
            || trimmed.starts_with("function ")
            || trimmed.starts_with("defmodule ")
            || trimmed.starts_with("defp ");
        if starts {
            let mut end = i;
            let mut depth = 1i32;
            let mut j = i + 1;
            while j < lines.len() {
                let t = lines[j].trim();
                if t.starts_with("def ") || t.starts_with("function ") || t.starts_with("do") {
                    depth += 1;
                }
                if t == "end" || t.starts_with("end ") {
                    depth -= 1;
                    if depth == 0 {
                        end = j;
                        break;
                    }
                }
                j += 1;
            }
            let name = trimmed
                .split_whitespace()
                .nth(1)
                .unwrap_or("")
                .split('(')
                .next()
                .unwrap_or("")
                .trim_end_matches(',')
                .to_string();
            symbols.push(Symbol {
                exported: !name.starts_with('_'),
                name,
                kind: "fn".into(),
                signature: trimmed.to_string(),
                docs: String::new(),
                generics: vec![],
                start_line: (i + 1) as u32,
                end_line: (end + 1) as u32,
                start_byte: 0,
                end_byte: 0,
                confidence: "medium".into(),
                method: "structural".into(),
            });
            i = end + 1;
            continue;
        }
        i += 1;
    }
    fill_bytes(source, symbols, Vec::new(), language)
}

fn extract_blocks(source: &str, language: &str, keywords: &[&str]) -> ParseOut {
    let mut symbols = Vec::new();
    let bytes = source.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if let Some(keyword) = keywords.iter().find(|kw| keyword_word(bytes, i, kw)) {
            let start = i;
            let (sig_end, body_end, _) = capture_sig_and_body(bytes, i);
            let signature = source[start..sig_end.min(source.len())].trim().to_string();
            let name = signature
                .split_whitespace()
                .nth(1)
                .unwrap_or("")
                .trim_matches(|c| c == '{' || c == '(')
                .to_string();
            if !name.is_empty() {
                symbols.push(Symbol {
                    name,
                    kind: (*keyword).into(),
                    signature,
                    docs: leading_docs(source, start),
                    generics: vec![],
                    exported: true,
                    start_line: Cur::new(source).line_of(start),
                    end_line: Cur::new(source).line_of(body_end.saturating_sub(1)),
                    start_byte: start as u32,
                    end_byte: body_end as u32,
                    confidence: "high".into(),
                    method: "structural".into(),
                });
            }
            i = body_end.max(i + 1);
            continue;
        }
        i += 1;
    }
    let mut out = ParseOut::empty(language);
    out.symbols = symbols;
    out
}

fn extract_sql(source: &str) -> ParseOut {
    let mut symbols = Vec::new();
    let mut at = 0;
    let mut line = 1;
    for (idx, (statement, visible)) in crate::syntax::split(source, "generic").iter().enumerate() {
        let trimmed = statement.trim();
        let offset = at + source[at..].find(trimmed).unwrap_or(0);
        line += source[at..offset].matches('\n').count() as u32;
        let start = line;
        line += trimmed.matches('\n').count() as u32;
        at = offset + trimmed.len();
        let upper = format!("{} ", visible.trim().to_ascii_uppercase());
        let kind = if upper.starts_with("CREATE ") {
            "create"
        } else if upper.starts_with("ALTER ") {
            "alter"
        } else if upper.starts_with("DROP ") || upper.starts_with("TRUNCATE ") {
            "destructive"
        } else if upper.starts_with("SELECT ") || upper.starts_with("WITH ") {
            "query"
        } else if upper.starts_with("INSERT ")
            || upper.starts_with("UPDATE ")
            || upper.starts_with("DELETE ")
        {
            "mutation"
        } else {
            "statement"
        };
        let name = trimmed
            .split_whitespace()
            .nth(2)
            .unwrap_or("statement")
            .trim_matches(|c| c == '(' || c == '"')
            .to_string();
        symbols.push(Symbol {
            name: format!("{kind}_{idx}_{name}"),
            kind: kind.into(),
            signature: trimmed.chars().take(500).collect(),
            docs: String::new(),
            generics: vec![],
            exported: true,
            start_line: start,
            end_line: line,
            start_byte: offset as u32,
            end_byte: at as u32,
            confidence: "medium".into(),
            method: "structural".into(),
        });
    }
    let mut out = ParseOut::empty("sql");
    out.symbols = symbols;
    out.notes.push("SQL statement splitter respects quotes and line comments; dynamic SQL inside strings is not executed".into());
    out
}

fn extract_xml(source: &str, language: &str) -> ParseOut {
    let mut symbols = Vec::new();
    for (idx, line) in source.lines().enumerate() {
        let trimmed = line.trim();
        for tag in [
            "schema",
            "element",
            "complexType",
            "message",
            "portType",
            "operation",
            "binding",
        ] {
            let needle = format!("<{tag}");
            if trimmed.contains(&needle) || trimmed.contains(&needle.to_ascii_lowercase()) {
                let name = attr(trimmed, "name").unwrap_or_else(|| tag.to_string());
                symbols.push(Symbol {
                    name,
                    kind: tag.into(),
                    signature: trimmed.to_string(),
                    docs: String::new(),
                    generics: vec![],
                    exported: true,
                    start_line: (idx + 1) as u32,
                    end_line: (idx + 1) as u32,
                    start_byte: 0,
                    end_byte: 0,
                    confidence: "medium".into(),
                    method: "structural".into(),
                });
            }
        }
    }
    fill_bytes(source, symbols, Vec::new(), language)
}

fn extract_lexical(source: &str, language: &str) -> ParseOut {
    let mut symbols = Vec::new();
    for (idx, line) in source.lines().enumerate() {
        let trimmed = line.trim();
        let name = lexical_name(language, trimmed);
        if let Some(name) = name {
            symbols.push(Symbol {
                name,
                kind: "decl".into(),
                signature: trimmed.to_string(),
                docs: String::new(),
                generics: vec![],
                exported: true,
                start_line: (idx + 1) as u32,
                end_line: (idx + 1) as u32,
                start_byte: 0,
                end_byte: 0,
                confidence: "low".into(),
                method: "lexical".into(),
            });
        }
    }
    let mut out = fill_bytes(source, symbols, Vec::new(), language);
    out.notes
        .push("lexical fallback is not a semantic reference graph".into());
    out
}

fn lexical_name(language: &str, line: &str) -> Option<String> {
    let parts: Vec<&str> = line.split_whitespace().collect();
    match language {
        "haskell" if parts.first() == Some(&"fn") || line.contains("::") => {
            Some(line.split("::").next().unwrap_or("").trim().to_string())
        }
        "clojure" if line.starts_with("(defn ") || line.starts_with("(defn- ") => {
            parts.get(1).map(|s| s.trim_matches('(').to_string())
        }
        "fsharp" if line.starts_with("let ") || line.starts_with("module ") => {
            parts.get(1).map(|s| s.to_string())
        }
        _ => crate::profiles::name(language, line),
    }
    .filter(|name| !name.is_empty())
}

fn fill_bytes(
    source: &str,
    mut symbols: Vec<Symbol>,
    imports: Vec<Import>,
    language: &str,
) -> ParseOut {
    for symbol in &mut symbols {
        if symbol.start_byte == 0 && symbol.end_byte == 0 {
            if let Some(pos) = source.find(&symbol.signature) {
                symbol.start_byte = pos as u32;
                symbol.end_byte = (pos + symbol.signature.len()) as u32;
            }
        }
    }
    let mut out = ParseOut::empty(language);
    out.symbols = symbols;
    out.imports = imports;
    out
}

fn conventions(source: &str, symbols: &[Symbol]) -> Conventions {
    let crlf = source.contains("\r\n");
    let indent = if source.contains("\n    ") || source.contains("\r\n    ") {
        "spaces4"
    } else if source.contains("\n\t") {
        "tabs"
    } else if source.contains("\n  ") {
        "spaces2"
    } else {
        "unknown"
    };
    let mut snake = 0;
    let mut camel = 0;
    for symbol in symbols {
        if symbol.name.contains('_') {
            snake += 1;
        } else if symbol.name.chars().any(|c| c.is_uppercase())
            && symbol.name.chars().any(|c| c.is_lowercase())
        {
            camel += 1;
        }
    }
    let naming = if snake > camel {
        "snake"
    } else if camel > 0 {
        "camel_or_pascal"
    } else {
        "unknown"
    };
    Conventions {
        indent: indent.into(),
        naming: naming.into(),
        newlines: if crlf {
            "crlf"
        } else if source.contains('\n') {
            "lf"
        } else {
            "none"
        }
        .into(),
    }
}

fn keyword_at(bytes: &[u8], i: usize, language: &str) -> bool {
    keywords(language)
        .iter()
        .any(|word| keyword_word(bytes, i, word))
}

fn keywords(language: &str) -> &'static [&'static str] {
    match language {
        "rust" => &[
            "fn", "struct", "enum", "trait", "impl", "use", "mod", "type", "const", "static",
        ],
        "go" => &["func", "type", "import"],
        "java" | "csharp" | "kotlin" | "scala" | "groovy" => &[
            "class",
            "interface",
            "enum",
            "void",
            "import",
            "package",
            "fun",
            "def",
        ],
        "c" | "cpp" | "objective-c" => &["#include", "#import"],
        "javascript" | "typescript" => &[
            "function",
            "class",
            "import",
            "export",
            "const",
            "let",
            "interface",
            "type",
            "enum",
        ],
        "php" => &[
            "function",
            "class",
            "interface",
            "trait",
            "namespace",
            "use",
        ],
        "swift" => &["func", "class", "struct", "enum", "protocol", "import"],
        "dart" => &["class", "void", "import", "enum", "mixin"],
        "zig" => &["fn", "pub", "const"],
        "solidity" => &[
            "function",
            "contract",
            "interface",
            "library",
            "event",
            "error",
        ],
        "perl" => &["sub", "use", "package"],
        "r" => &["function"],
        _ => &["fn", "function", "class", "def"],
    }
}

fn keyword_word(bytes: &[u8], i: usize, word: &str) -> bool {
    let wb = word.as_bytes();
    if i + wb.len() > bytes.len() || &bytes[i..i + wb.len()] != wb {
        return false;
    }
    if i > 0 && is_ident(bytes[i - 1]) {
        return false;
    }
    let end = i + wb.len();
    !(end < bytes.len() && is_ident(bytes[end]) && !word.starts_with('#'))
}

fn is_ident(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn rewind_modifiers(bytes: &[u8], i: usize, language: &str) -> usize {
    let mut start = i;
    let prefix = &bytes[..i];
    let text = String::from_utf8_lossy(prefix);
    let trimmed = text.trim_end();
    let mods: &[&str] = match language {
        "rust" => &[
            "pub",
            "async",
            "unsafe",
            "const",
            "extern",
            "pub(crate)",
            "pub(super)",
        ],
        "typescript" | "javascript" => &[
            "export",
            "async",
            "default",
            "public",
            "private",
            "protected",
            "static",
            "abstract",
        ],
        "java" | "csharp" | "kotlin" | "swift" => &[
            "public",
            "private",
            "protected",
            "static",
            "final",
            "async",
            "override",
            "internal",
        ],
        "php" => &[
            "public",
            "private",
            "protected",
            "static",
            "final",
            "abstract",
        ],
        "go" => &[],
        _ => &["public", "private", "export", "async", "static"],
    };
    for modifier in mods {
        if trimmed.ends_with(modifier) {
            if let Some(pos) = trimmed.rfind(modifier) {
                let before_ok = pos == 0
                    || trimmed
                        .as_bytes()
                        .get(pos - 1)
                        .is_none_or(|b| b.is_ascii_whitespace());
                if before_ok {
                    start = pos;
                }
            }
        }
    }
    // Include a run of modifiers on the same declaration by walking back over whitespace and known words.
    let head = &source_head(bytes, start);
    let _ = head;
    start
}

fn source_head(bytes: &[u8], end: usize) -> String {
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

fn capture_sig_and_body(bytes: &[u8], keyword: usize) -> (usize, usize, bool) {
    let mut i = keyword;
    let mut paren = 0i32;
    let mut bracket = 0i32;
    let mut angle = 0i32;
    let mut brace = 0i32;
    let mut sig_end = keyword;
    let mut seen_sig_end = false;
    while i < bytes.len() {
        if bytes[i] == b'/' && i + 1 < bytes.len() && (bytes[i + 1] == b'/' || bytes[i + 1] == b'*')
        {
            i = if bytes[i + 1] == b'/' {
                skip_line(bytes, i)
            } else {
                skip_block_comment(bytes, i + 2)
            };
            continue;
        }
        if let Some(next) = skip_string(bytes, i, "rust") {
            i = next;
            continue;
        }
        match bytes[i] {
            b'(' => paren += 1,
            b')' => paren -= 1,
            b'[' => bracket += 1,
            b']' => bracket -= 1,
            b'<' => angle += 1,
            b'>' => angle -= 1,
            b'{' if paren == 0 && bracket == 0 && angle == 0 => {
                sig_end = i;
                seen_sig_end = true;
                brace = 1;
                i += 1;
                break;
            }
            b';' if paren <= 0 && bracket <= 0 && brace == 0 => {
                return (i + 1, i + 1, true);
            }
            _ => {}
        }
        i += 1;
    }
    if !seen_sig_end {
        return (bytes.len(), bytes.len(), false);
    }
    while i < bytes.len() && brace > 0 {
        if let Some(next) = skip_string(bytes, i, "rust") {
            i = next;
            continue;
        }
        match bytes[i] {
            b'{' => brace += 1,
            b'}' => brace -= 1,
            _ => {}
        }
        i += 1;
    }
    (sig_end, i, true)
}

fn capture_paren(bytes: &[u8], start: usize) -> usize {
    let mut i = start;
    let mut depth = 0i32;
    let mut seen = false;
    while i < bytes.len() {
        match bytes[i] {
            b'(' => {
                depth += 1;
                seen = true;
            }
            b')' => {
                depth -= 1;
                if seen && depth == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    bytes.len()
}

fn is_line_comment(bytes: &[u8], i: usize, language: &str) -> bool {
    if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
        return true;
    }
    if bytes[i] == b'#'
        && !matches!(
            language,
            "rust" | "javascript" | "typescript" | "java" | "csharp" | "go" | "c" | "cpp"
        )
    {
        return language == "python"
            || language == "bash"
            || language == "ruby"
            || language == "perl"
            || language == "r";
    }
    false
}

fn is_block_comment(bytes: &[u8], i: usize, _language: &str) -> bool {
    i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*'
}

fn skip_line(bytes: &[u8], i: usize) -> usize {
    bytes[i..]
        .iter()
        .position(|b| *b == b'\n')
        .map(|p| i + p + 1)
        .unwrap_or(bytes.len())
}

fn skip_block_comment(bytes: &[u8], i: usize) -> usize {
    let mut j = i;
    while j + 1 < bytes.len() {
        if bytes[j] == b'*' && bytes[j + 1] == b'/' {
            return j + 2;
        }
        j += 1;
    }
    bytes.len()
}

fn skip_string(bytes: &[u8], i: usize, _language: &str) -> Option<usize> {
    let quote = bytes[i];
    if quote != b'"' && quote != b'\'' && quote != b'`' {
        return None;
    }
    if i > 0 && bytes[i - 1] == b'\\' {
        return None;
    }
    let mut j = i + 1;
    while j < bytes.len() {
        if bytes[j] == b'\\' {
            j += 2;
            continue;
        }
        if bytes[j] == quote {
            return Some(j + 1);
        }
        j += 1;
    }
    Some(bytes.len())
}

fn declaration_name(language: &str, signature: &str) -> Option<String> {
    let sig = signature.trim();
    if sig.starts_with("use ")
        || sig.starts_with("import ")
        || sig.starts_with("package ")
        || sig.starts_with("#include")
        || sig.starts_with("from ")
    {
        return None;
    }
    if language == "rust" && sig.contains("impl") && !sig.contains("fn ") {
        let name = sig
            .split_whitespace()
            .last()
            .unwrap_or("")
            .trim_matches(|c| "{}() ".contains(c));
        if !name.is_empty() && name != "impl" {
            return Some(name.to_string());
        }
    }
    let tokens: Vec<&str> = sig
        .split(|c: char| c.is_whitespace() || c == '(' || c == '{' || c == '<' || c == ':')
        .filter(|t| !t.is_empty())
        .collect();
    let keys = [
        "fn",
        "func",
        "function",
        "class",
        "struct",
        "enum",
        "trait",
        "interface",
        "type",
        "const",
        "let",
        "var",
        "mod",
        "def",
        "fun",
        "sub",
        "contract",
        "message",
        "service",
    ];
    if let Some(pos) = tokens.iter().position(|token| keys.contains(token)) {
        let name = tokens
            .get(pos + 1)?
            .trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '_');
        if !name.is_empty() && !matches!(name, "fn" | "function" | "class") {
            return Some(name.to_string());
        }
    }
    None
}

fn kind_of(signature: &str) -> String {
    let lower = signature.to_ascii_lowercase();
    for kind in [
        "fn",
        "func",
        "function",
        "class",
        "struct",
        "enum",
        "trait",
        "interface",
        "impl",
        "contract",
        "module",
    ] {
        if lower.contains(kind) {
            return if kind == "func" || kind == "function" {
                "fn"
            } else {
                kind
            }
            .into();
        }
    }
    "decl".into()
}

fn generics_of(signature: &str) -> Vec<String> {
    let bytes = signature.as_bytes();
    let Some(start) = bytes.iter().position(|b| *b == b'<') else {
        return Vec::new();
    };
    let mut depth = 0i32;
    let mut end = start;
    for (idx, byte) in bytes.iter().enumerate().skip(start) {
        if *byte == b'<' {
            depth += 1;
        } else if *byte == b'>' {
            depth -= 1;
            if depth == 0 {
                end = idx;
                break;
            }
        }
    }
    if end <= start {
        return Vec::new();
    }
    signature[start + 1..end]
        .split(',')
        .map(|part| part.trim().to_string())
        .filter(|part| !part.is_empty())
        .collect()
}

fn is_exported(language: &str, signature: &str, name: &str) -> bool {
    match language {
        "rust" => signature.contains("pub ") || signature.starts_with("pub"),
        "go" => name.chars().next().is_some_and(|c| c.is_uppercase()),
        "java" | "csharp" | "kotlin" | "swift" | "php" => {
            signature.contains("public") || signature.contains("export")
        }
        "javascript" | "typescript" => signature.contains("export"),
        "python" => !name.starts_with('_'),
        _ => {
            signature.contains("export")
                || signature.contains("public")
                || signature.contains("pub ")
        }
    }
}

fn leading_docs(source: &str, start: usize) -> String {
    let prefix = &source[..start];
    let mut docs = Vec::new();
    for line in prefix.lines().rev() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if docs.is_empty() {
                continue;
            }
            break;
        }
        if let Some(rest) = trimmed
            .strip_prefix("///")
            .or_else(|| trimmed.strip_prefix("//!"))
        {
            docs.push(rest.trim().to_string());
            continue;
        }
        if trimmed.starts_with('*')
            || trimmed.starts_with("/**")
            || trimmed.starts_with("/*")
            || trimmed.starts_with('#')
        {
            let cleaned = trimmed.trim_start_matches(['/', '*', '#', ' ']);
            if !cleaned.is_empty() {
                docs.push(cleaned.to_string());
            }
            continue;
        }
        break;
    }
    docs.reverse();
    docs.join("\n")
}

fn import_from(language: &str, source: &str, start: usize, end: usize) -> Option<Import> {
    let text = source[start..end.min(source.len())].trim();
    let line = Cur::new(source).line_of(start);
    if language == "rust" && text.starts_with("use ") {
        let path = text
            .trim_start_matches("use ")
            .trim_end_matches(';')
            .trim()
            .to_string();
        return Some(Import {
            path,
            names: vec![],
            line,
            dynamic: false,
            kind: "import".into(),
        });
    }
    if (language == "javascript" || language == "typescript") && text.starts_with("import ") {
        let path = text
            .split("from")
            .nth(1)
            .unwrap_or("")
            .trim()
            .trim_matches(|c| c == '"' || c == '\'' || c == ';')
            .to_string();
        return Some(Import {
            path,
            names: vec![],
            line,
            dynamic: false,
            kind: "import".into(),
        });
    }
    if language == "java" && text.starts_with("import ") {
        return Some(Import {
            path: text
                .trim_start_matches("import ")
                .trim_end_matches(';')
                .trim()
                .to_string(),
            names: vec![],
            line,
            dynamic: false,
            kind: "import".into(),
        });
    }
    if language == "go" && text.starts_with("import ") {
        return Some(Import {
            path: text
                .trim_matches(|c| c == '"' || c == ';')
                .replace("import", "")
                .trim()
                .to_string(),
            names: vec![],
            line,
            dynamic: false,
            kind: "import".into(),
        });
    }
    if (language == "c" || language == "cpp" || language == "objective-c")
        && (text.starts_with("#include") || text.starts_with("#import"))
    {
        return Some(Import {
            path: text
                .split_whitespace()
                .nth(1)
                .unwrap_or("")
                .trim_matches(|c| c == '"' || c == '<' || c == '>')
                .to_string(),
            names: vec![],
            line,
            dynamic: false,
            kind: "include".into(),
        });
    }
    if language == "php" && (text.starts_with("use ") || text.starts_with("require")) {
        return Some(Import {
            path: text.to_string(),
            names: vec![],
            line,
            dynamic: false,
            kind: "import".into(),
        });
    }
    if language == "csharp" && text.starts_with("using ") {
        return Some(Import {
            path: text
                .trim_start_matches("using ")
                .trim_end_matches(';')
                .trim()
                .to_string(),
            names: vec![],
            line,
            dynamic: false,
            kind: "import".into(),
        });
    }
    None
}

fn function_keyword(bytes: &[u8], i: usize, _language: &str) -> bool {
    ["fn", "func", "function", "fun", "sub"]
        .iter()
        .any(|word| keyword_word(bytes, i, word))
}

fn dynamic_import_at(bytes: &[u8], i: usize, language: &str) -> bool {
    matches!(language, "javascript" | "typescript")
        && keyword_word(bytes, i, "import")
        && bytes.get(i + "import".len()).copied() == Some(b'(')
}

fn between(text: &str, open: char, close: char) -> &str {
    let start = text.find(open).map(|p| p + 1).unwrap_or(0);
    let end = text.rfind(close).unwrap_or(text.len());
    if end > start {
        &text[start..end]
    } else {
        ""
    }
}

fn py_name(sig: &str) -> String {
    let without = sig
        .trim()
        .trim_start_matches("async ")
        .trim_start_matches("def ")
        .trim_start_matches("class ");
    without
        .split(['(', ':'])
        .next()
        .unwrap_or("")
        .trim()
        .to_string()
}

fn py_docs(lines: &[&str], start: usize) -> String {
    let mut docs = Vec::new();
    let mut k = start;
    while k > 0 {
        k -= 1;
        let trimmed = lines[k].trim();
        if trimmed.is_empty() {
            if docs.is_empty() {
                continue;
            }
            break;
        }
        if let Some(rest) = trimmed.strip_prefix('#') {
            docs.push(rest.trim().to_string());
        } else {
            break;
        }
    }
    docs.reverse();
    docs.join("\n")
}

fn py_import(trimmed: &str, line: u32) -> Import {
    if let Some(rest) = trimmed.strip_prefix("from ") {
        let mut parts = rest.split(" import ");
        let path = parts.next().unwrap_or("").trim().to_string();
        let names = parts
            .next()
            .unwrap_or("")
            .split(',')
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty())
            .collect();
        Import {
            path,
            names,
            line,
            dynamic: false,
            kind: "import".into(),
        }
    } else {
        Import {
            path: trimmed.trim_start_matches("import ").trim().to_string(),
            names: vec![],
            line,
            dynamic: false,
            kind: "import".into(),
        }
    }
}

fn attr(line: &str, name: &str) -> Option<String> {
    let needle = format!("{name}=\"");
    let start = line.find(&needle)? + needle.len();
    let end = line[start..].find('"')? + start;
    Some(line[start..end].to_string())
}

pub fn builtin_names(language: &str) -> &'static [&'static str] {
    match language {
        "rust" => &[
            "Ok", "Err", "Some", "None", "Vec", "String", "Option", "Result", "println", "format",
            "vec",
        ],
        "python" => &[
            "print", "len", "range", "str", "int", "dict", "list", "open", "super",
        ],
        "javascript" | "typescript" => &[
            "console", "Math", "JSON", "Object", "Array", "Promise", "fetch", "require",
        ],
        "go" => &["fmt", "len", "make", "append", "panic", "println", "error"],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn ambiguous_headers_use_code_outside_comments_and_literals() {
        let path = Path::new("api.h");
        for decl in [
            "namespace v2 { int read(); }",
            "template <class T> struct Result {};",
            "class Client {};",
            "std::string read();",
        ] {
            let parsed = extract(path, decl);
            assert_eq!(parsed.language, "cpp");
            assert!(parsed.notes.iter().all(|s| !s.contains("syntax issues")));
        }
        assert_eq!(
            detect(path, "@interface View : Object\n@end"),
            "objective-c"
        );
        assert_eq!(detect(path, "// namespace test\n/* template <x> */\nconst char *s=\"class Client\";\nint namespace_id;\nint class;"),"c");
        assert_eq!(
            detect(
                path,
                "#ifdef __cplusplus\nextern \"C\" {\n#endif\nint copy(int x);"
            ),
            "c"
        );
        assert_eq!(detect(Path::new("api.c"), "int namespace;"), "c");
        assert_eq!(detect(Path::new("api.hxx"), "int copy();"), "cpp");
    }

    #[test]
    fn rust_multiline_signature_docs_generics_and_range() {
        let src = "/// Adds values.\npub fn add<T: Add>(\n    left: T,\n    right: T,\n) -> T {\n    left\n}\n";
        let parsed = extract(Path::new("src/lib.rs"), src);
        assert_eq!(parsed.tier, "syntax");
        let sym = parsed
            .symbols
            .iter()
            .find(|s| s.name == "add")
            .expect("add");
        assert!(sym.exported);
        assert!(sym.signature.contains("left: T"));
        assert!(sym.signature.contains("right: T"));
        assert!(sym.docs.contains("Adds values"));
        assert!(sym.generics.iter().any(|g| g.contains('T')));
        assert_eq!(sym.start_line, 2);
        assert!(sym.end_line >= 6);
        assert_eq!(sym.method, "tree-sitter");
        assert_eq!(sym.confidence, "high");
        assert!(src[sym.start_byte as usize..sym.end_byte as usize].contains("fn add"));
    }

    #[test]
    fn python_import_and_multiline_def() {
        let src = "# greet someone\ndef greet(\n    name: str,\n) -> str:\n    return name\n";
        let parsed = extract(Path::new("app.py"), src);
        assert_eq!(parsed.symbols[0].name, "greet");
        assert!(parsed.symbols[0].signature.contains("name: str"));
        assert!(parsed.symbols[0].docs.contains("greet someone"));
    }

    #[test]
    fn javascript_dynamic_import_is_labeled() {
        let src = "export function load() {\n  return import('./plugin.js');\n}\n";
        let parsed = extract(Path::new("web.ts"), src);
        assert!(parsed
            .symbols
            .iter()
            .any(|s| s.name == "load" && s.exported));
        assert!(parsed
            .imports
            .iter()
            .any(|i| i.dynamic && i.path.contains("plugin.js")));
        assert!(parsed
            .notes
            .iter()
            .any(|n| n.contains("not semantic") || n.contains("unresolved")));
    }

    #[test]
    fn sql_respects_semicolon_inside_string() {
        let src = "SELECT ';';\nDROP TABLE users;\n";
        let parsed = extract(Path::new("m.sql"), src);
        assert!(parsed.symbols.iter().any(|s| s.kind == "query"));
        assert!(parsed.symbols.iter().any(|s| s.kind == "destructive"));
    }

    #[test]
    fn shell_and_config_keep_repo_paths() {
        assert_eq!(
            language_of(Path::new("scripts/rotate.ps1")),
            Some("powershell")
        );
        assert_eq!(language_of(Path::new(".env")), Some("env"));
        assert_eq!(language_of(Path::new("deploy/app.yaml")), Some("yaml"));
        assert_eq!(language_of(Path::new("web/page.html")), Some("html"));
        let parsed = extract(
            Path::new("scripts/invoice.ps1"),
            "Write-Output \"run\"\npython src/area00/price.py\n",
        );
        assert_eq!(parsed.language, "powershell");
        assert!(parsed
            .imports
            .iter()
            .any(|import| import.path == "src/area00/price.py"));
    }

    #[test]
    fn lexical_fallback_is_not_called_semantic() {
        let src = "name :: Int -> Int\n";
        let parsed = extract(Path::new("A.hs"), src);
        assert!(parsed.symbols.iter().all(|s| s.method == "lexical"));
        assert!(parsed.notes.iter().any(|n| n.contains("not a semantic")));
    }
}
