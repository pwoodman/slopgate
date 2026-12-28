//! Bounded concrete-syntax analysis. Parse errors never count as test results.
use crate::{parse::Symbol, util, Result, SgError};
use serde::Serialize;
use std::{
    ops::ControlFlow,
    path::Path,
    time::{Duration, Instant},
};
use tree_sitter::{Language, Node, ParseOptions, Parser};

fn grammar(name: &str) -> Option<Language> {
    Some(match name {
        "javascript" => tree_sitter_javascript::LANGUAGE.into(),
        "python" => tree_sitter_python::LANGUAGE.into(),
        "typescript" => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
        "tsx" => tree_sitter_typescript::LANGUAGE_TSX.into(),
        "java" => tree_sitter_java::LANGUAGE.into(),
        "csharp" => tree_sitter_c_sharp::LANGUAGE.into(),
        "cpp" => tree_sitter_cpp::LANGUAGE.into(),
        "c" => tree_sitter_c::LANGUAGE.into(),
        "rust" => tree_sitter_rust::LANGUAGE.into(),
        "php" => tree_sitter_php::LANGUAGE_PHP.into(),
        "go" => tree_sitter_go::LANGUAGE.into(),
        "kotlin" => tree_sitter_kotlin_ng::LANGUAGE.into(),
        "lua" => tree_sitter_lua::LANGUAGE.into(),
        "assembly" => tree_sitter_asm::LANGUAGE.into(),
        "swift" => tree_sitter_swift::LANGUAGE.into(),
        "ruby" => tree_sitter_ruby::LANGUAGE.into(),
        "dart" => tree_sitter_dart::LANGUAGE.into(),
        "r" => tree_sitter_r::LANGUAGE.into(),
        "nix" => tree_sitter_nix::LANGUAGE.into(),
        "gdscript" => tree_sitter_gdscript::LANGUAGE.into(),
        "vbnet" => tree_sitter_vb_dotnet::LANGUAGE.into(),
        "vba" => wicked_estate_tree_sitter_vba::LANGUAGE.into(),
        "groovy" => tree_sitter_groovy::LANGUAGE.into(),
        "perl" => tree_sitter_perl::LANGUAGE.into(),
        "matlab" => tree_sitter_matlab::LANGUAGE.into(),
        "zig" => tree_sitter_zig::LANGUAGE.into(),
        "lisp" => tree_sitter_commonlisp::LANGUAGE_COMMONLISP.into(),
        "elixir" => tree_sitter_elixir::LANGUAGE.into(),
        "objective-c" => tree_sitter_objc::LANGUAGE.into(),
        "haskell" => tree_sitter_haskell::LANGUAGE.into(),
        "scala" => tree_sitter_scala::LANGUAGE.into(),
        "powershell" => tree_sitter_powershell::LANGUAGE.into(),
        "bash" => tree_sitter_bash::LANGUAGE.into(),
        "html" => tree_sitter_html::LANGUAGE.into(),
        "css" => tree_sitter_css::LANGUAGE.into(),
        "yaml" => tree_sitter_yaml::LANGUAGE.into(),
        "json" => tree_sitter_json::LANGUAGE.into(),
        "toml" => tree_sitter_toml_ng::LANGUAGE.into(),
        "terraform" => tree_sitter_hcl::LANGUAGE.into(),
        "fish" => tree_sitter_fish::language(),
        _ => return None,
    })
}

pub fn supports(lang: &str) -> bool {
    grammar(lang).is_some()
}

#[derive(Serialize, Debug, Clone)]
pub struct Issue {
    pub line: usize,
    pub column_byte: usize,
    pub from: usize,
    pub to: usize,
    pub kind: String,
    pub missing: bool,
}
#[derive(Default, Debug)]
pub struct Analysis {
    pub imports: Vec<crate::parse::Import>,
    pub issues: Vec<Issue>,
    pub declarations: Vec<Symbol>,
    pub issue_count: usize,
    pub complete: bool,
    pub grammar: String,
}

pub fn analyze(path: &Path, lang: &str, source: &str) -> Option<Analysis> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let id = match ext.as_str() {
        "tsx" => "tsx",
        "scss" | "less" | "sass" | "vue" | "svelte" | "mm" => return None,
        _ => lang,
    };
    grammar(id)?;
    let mut output = Analysis {
        grammar: id.into(),
        ..Default::default()
    };
    let start = Instant::now();
    let Some(tree) = parse_bounded(id, source, start) else {
        return Some(output);
    };
    let mut cursor = tree.walk();
    let root_error = cursor.node().has_error();
    for n in 0..200_000 {
        if n % 1024 == 0 && start.elapsed() > Duration::from_millis(250) {
            break;
        }
        let node = cursor.node();
        if matches!(id, "typescript" | "javascript" | "tsx")
            && matches!(node.kind(), "import_statement" | "export_statement")
        {
            if let Some(value) = node
                .child_by_field_name("source")
                .and_then(|v| v.utf8_text(source.as_bytes()).ok())
            {
                output.imports.push(crate::parse::Import {
                    path: value.trim_matches(['\'', '"']).to_owned(),
                    names: vec![],
                    line: node.start_position().row as u32 + 1,
                    dynamic: false,
                    kind: if node.kind() == "export_statement" {
                        "reexport"
                    } else {
                        "import"
                    }
                    .into(),
                });
            }
        }
        if node.is_error() || node.is_missing() {
            output.issue_count += 1;
            if output.issues.len() < 5 {
                output.issues.push(Issue {
                    line: node.start_position().row + 1,
                    column_byte: node.start_position().column + 1,
                    from: node.start_byte(),
                    to: node.end_byte(),
                    kind: node.kind().into(),
                    missing: node.is_missing(),
                });
            }
        } else if output.declarations.len() < 2048 && node.is_named() {
            if let Some(symbol) = declaration(node, source, id) {
                output.declarations.push(symbol);
            }
        }
        if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                output.complete = !root_error || output.issue_count > 0;
                return Some(output);
            }
        }
    }
    Some(output)
}

fn declaration(node: Node<'_>, source: &str, lang: &str) -> Option<Symbol> {
    let kind = node.kind();
    if !matches!(
        kind,
        "function_item"
            | "struct_item"
            | "enum_item"
            | "trait_item"
            | "type_item"
            | "class_definition"
            | "function_definition"
            | "function_declaration"
            | "method_declaration"
            | "method_definition"
            | "class_declaration"
            | "interface_declaration"
            | "type_alias_declaration"
            | "type_spec"
            | "method"
            | "singleton_method"
            | "class"
            | "module"
            | "function_statement"
            | "function_signature"
            | "variable_declarator"
            | "function_definition_statement"
            | "object_declaration"
            | "function"
            | "type_declaration"
            | "enum_declaration"
            | "record_declaration"
            | "constructor_declaration"
            | "function_declarator"
            | "function_declaration_statement"
    ) {
        return None;
    }
    if kind == "variable_declarator"
        && !node
            .child_by_field_name("value")
            .is_some_and(|n| matches!(n.kind(), "function_expression" | "arrow_function"))
    {
        return None;
    }
    let mut identifier = node
        .child_by_field_name("name")
        .or_else(|| node.child_by_field_name("declarator"))?;
    for _ in 0..5 {
        if let Some(d) = identifier.child_by_field_name("declarator") {
            identifier = d;
        } else {
            break;
        }
    }
    let name = source.get(identifier.byte_range())?;
    if name.is_empty() || name.len() > 160 || name.contains(['\n', '\r', '(', ')']) {
        return None;
    }
    let parent = node.parent();
    let export = parent.is_some_and(|n| n.kind() == "export_statement");
    let start = if export { parent? } else { node };
    let last = node
        .child_by_field_name("body")
        .map_or(node.end_byte(), |b| b.start_byte());
    let signature = source.get(start.start_byte()..last)?.trim();
    let exported = export
        || signature.starts_with("pub ")
        || signature.starts_with("public ")
        || (lang == "python" && !name.starts_with('_'))
        || (lang == "go" && name.chars().next()?.is_uppercase());
    Some(Symbol {
        name: name.into(),
        kind: kind.into(),
        signature: signature.chars().take(240).collect(),
        docs: String::new(),
        generics: vec![],
        exported,
        start_line: start.start_position().row as u32 + 1,
        end_line: node.end_position().row as u32 + 1,
        start_byte: start.start_byte() as u32,
        end_byte: node.end_byte() as u32,
        confidence: if node.has_error() { "low" } else { "high" }.into(),
        method: "tree-sitter".into(),
    })
}

pub fn probe(root: &Path, path: &str, limit: u64) -> Result<serde_json::Value> {
    if path
        .replace('\\', "/")
        .split('/')
        .any(|p| matches!(p.to_ascii_lowercase().as_str(), ".git" | ".slopgate"))
    {
        return Err(SgError::fail(
            "protected_path",
            "Choose a project source file",
        ));
    }
    let file = util::resolve_inside(root, path)?;
    let bytes = util::read_bytes_limited(&file, limit.min(2097152))?;
    let source = std::str::from_utf8(&bytes)
        .map_err(|_| SgError::unverified("encoding", "Expected UTF-8"))?;
    let context = crate::context::read(root, path);
    let lang = context
        .as_ref()
        .and_then(|v| v["language"].as_str())
        .unwrap_or_else(|| crate::parse::detect(&file, source));
    let out = analyze(&file, lang, source)
        .ok_or_else(|| SgError::unverified("grammar", "No exact grammar for this file"))?;
    Ok(
        serde_json::json!({"grammar":out.grammar,"context":context,"engine":"tree-sitter","status":if !out.complete{"UNVERIFIED"}else if out.issue_count>0{"FAIL"}else{"PASS"},
        "expected_hash":util::sha256_hex(&bytes),"declarations":out.declarations.len(),
        "issues":out.issues,"issue_count":out.issue_count,"native_status":"UNVERIFIED"}),
    )
}

pub(crate) fn parse_bounded(id: &str, source: &str, start: Instant) -> Option<tree_sitter::Tree> {
    let mut parser = Parser::new();
    let language = grammar(id)?;
    if source.len() > 2_097_152 || parser.set_language(&language).is_err() {
        return None;
    }
    let expired = || start.elapsed() > Duration::from_millis(250);
    let mut check = |_: &tree_sitter::ParseState| {
        if expired() {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    };
    let settings = ParseOptions::new().progress_callback(&mut check);
    parser.parse_with_options(
        &mut |byte, _| &source.as_bytes()[byte..],
        None,
        Some(settings),
    )
}
