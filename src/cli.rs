use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};

use crate::engine::Engine;
use crate::error::ExitClass;

#[derive(Parser)]
#[command(
    name = "slopgate",
    version,
    about = "Evidence-backed change verification for coding agents"
)]
struct Cli {
    #[arg(long, global = true)]
    root: Option<PathBuf>,
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    Serve {
        #[arg(long)]
        http: Option<std::net::SocketAddr>,
    },
    Gc,
    /// Save one advisory architecture sample for the active task.
    RecordReview,
    /// Select a launcher profile without creating project state.
    Workflow,
    Begin {
        #[arg(long)]
        title: String,
        #[arg(long)]
        requirement: Vec<String>,
        #[arg(long)]
        acceptance: Vec<String>,
        #[arg(long)]
        scope: Vec<String>,
        #[arg(long, default_value = "baseline")]
        mode: String,
        #[arg(long)]
        base_ref: Option<String>,
    },
    Check {
        #[arg(long)]
        scope: Option<String>,
    },
    /// Print the debug trace and the one next action.
    Trace {
        #[arg(long, default_value_t = 8)]
        limit: u32,
    },
    Impact {
        #[arg(long)]
        path: Vec<String>,
        #[arg(long, default_value = "both")]
        direction: String,
        #[arg(long, default_value_t = 4)]
        depth: u32,
    },
    Docs {
        query: String,
        #[arg(long)]
        package: Option<String>,
        #[arg(long)]
        version: Option<String>,
        #[arg(long)]
        network: bool,
    },
    Report {
        /// doctor, requirements, rules, capabilities, change_review or review_history.
        #[arg(long, default_value = "doctor")]
        kind: String,
        /// Limit change_review rows to this project-relative file or directory.
        #[arg(long)]
        target: Option<String>,
    },
    Doctor,
    Init,
    InstallHook {
        #[arg(long)]
        host: String,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        uninstall: bool,
    },
    Benchmark {
        #[arg(long)]
        graders: bool,
        /// Run the same harness once without MCP and once through MCP tools.
        #[arg(long)]
        compare: bool,
        #[arg(long)]
        tier: Option<String>,
    },
    SelfTest,
}

pub fn run_from(args: Vec<String>) -> ExitCode {
    let cli = match Cli::try_parse_from(args) {
        Ok(cli) => cli,
        Err(err) => {
            let code = match err.kind() {
                clap::error::ErrorKind::DisplayHelp | clap::error::ErrorKind::DisplayVersion => 0,
                _ => ExitClass::Internal as u8,
            };
            let _ = err.print();
            return ExitCode::from(code);
        }
    };
    let root = cli
        .root
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let result = match cli.command {
        Command::Workflow => crate::workflow::detect(&root),
        Command::Gc => Engine::open(root).and_then(|e|e.gc()),
        Command::RecordReview => Engine::open(root).and_then(|e| e.record_review()),
        Command::Serve {http} => { if let Some(addr)=http{std::process::exit(crate::mcp::serve_http(root,addr));}
            std::process::exit(crate::mcp::serve(root));
        }
        Command::Begin { title, requirement, acceptance, scope, mode, base_ref } => {
            Engine::open(root).and_then(|engine| engine.begin(&title, requirement, acceptance, scope, &mode, base_ref.as_deref()))
        }
        Command::Check { scope } => Engine::open(root).and_then(|engine| engine.verify(scope.as_deref())),
        Command::Trace { limit } => Engine::open(root).and_then(|engine| engine.trace(limit)),
        Command::Impact { path, direction, depth } => Engine::open(root).and_then(|engine| engine.impact(&path, &direction, depth, None)),
        Command::Docs { query, package, version, network } => {
            Engine::open(root).and_then(|engine| engine.find_docs(&query, package.as_deref(), version.as_deref(), network))
        }
        Command::Doctor => Engine::open(root).and_then(|engine| engine.doctor()),
        Command::Report { kind, target } => report(&root, &kind, target.as_deref()),
        Command::Init => init(&root),
        Command::InstallHook { host, dry_run, uninstall } => {
            crate::hooks::apply(&root, &host, uninstall, dry_run).map(|plan| serde_json::json!({"path": plan.path, "enforceable": plan.enforceable, "note": plan.note, "dry_run": dry_run}))
        }
        Command::Benchmark { graders, compare, tier } => {
            if compare {
                crate::benchmark::compare(tier.as_deref())
            } else {
                crate::benchmark::run(&root, graders, tier.as_deref())
            }
        }
        Command::SelfTest => self_test(&root),
    };
    match result {
        Ok(value) => {
            if cli.json {
                println!(
                    "{}",
                    serde_json::to_string(&value).unwrap_or_else(|_| "{}".into())
                );
            } else {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".into())
                );
            }
            let status = value
                .get("status")
                .and_then(|v| v.as_str())
                .unwrap_or("PASS");
            ExitCode::from(match status {
                "FAIL" => 1,
                "UNVERIFIED" => 2,
                "INTERNAL" => 3,
                _ => 0,
            })
        }
        Err(err) => {
            let payload = err.response();
            if cli.json {
                println!("{}", payload);
            } else {
                eprintln!("slopgate: {err}");
            }
            ExitCode::from(err.class as u8)
        }
    }
}

fn init(root: &std::path::Path) -> crate::error::Result<serde_json::Value> {
    std::fs::create_dir_all(crate::util::resolve_inside(root, ".slopgate")?)?;
    let policy_path = crate::util::resolve_inside(root, ".slopgate/policy.json")?;
    if !policy_path.exists() {
        crate::util::write_json(&policy_path, &crate::policy::Policy::default())?;
    }
    Ok(serde_json::json!({"status": "PASS", "policy": policy_path}))
}

fn report(
    root: &std::path::Path,
    kind: &str,
    target: Option<&str>,
) -> crate::error::Result<serde_json::Value> {
    match kind {
        "change_review" => Engine::open(root.to_path_buf())?.probe(kind, target.unwrap_or("")),
        _ if target.is_some() => Err(crate::SgError::fail(
            "args",
            "--target requires --kind change_review",
        )),
        "review_history" => Engine::open(root.to_path_buf())?.probe(kind, ""),
        "requirements" => Ok(serde_json::json!({"rows": crate::engine::requirement_catalog()})),
        "rules" => Ok(serde_json::json!({
            "count": crate::rules::rule_count(),
            "rules": crate::rules::catalog_rows().into_iter().map(|(id, slug, title, class, blocking)| {
                serde_json::json!({"id": id, "slug": slug, "title": title, "class": class, "blocking": blocking, "test": "rules::tests::positive_negative_and_legacy_fixtures"})
            }).collect::<Vec<_>>()
        })),
        "capabilities" => Ok(
            serde_json::json!({"tools": crate::adapters::discover(), "languages": language_matrix(),"coverage":crate::profiles::report(root)}),
        ),
        _ => Engine::open(root.to_path_buf()).and_then(|engine| engine.doctor()),
    }
}

fn language_matrix() -> Vec<serde_json::Value> {
    [
        "rust",
        "python",
        "typescript",
        "javascript",
        "go",
        "java",
        "cpp",
        "c",
        "csharp",
        "ruby",
        "php",
        "bash",
        "kotlin",
        "swift",
        "scala",
        "dart",
        "lua",
        "sql",
        "elixir",
        "haskell",
        "zig",
        "r",
        "perl",
        "groovy",
        "objective-c",
        "solidity",
        "julia",
        "clojure",
        "fsharp",
        "protobuf",
        "graphql",
        "wsdl",
        "xsd",
        "powershell",
        "fish",
        "tsx",
        "html",
        "css",
        "json",
        "jsonc",
        "yaml",
        "toml",
        "csv",
        "xml",
        "terraform",
    ]
    .into_iter()
    .chain(crate::profiles::LANGUAGES.iter().map(|p| p.language))
    .collect::<std::collections::BTreeSet<_>>()
    .into_iter()
    .map(|lang| serde_json::json!({"language": lang, "tier": crate::parse::tier_of(lang)}))
    .collect()
}

fn self_test(root: &std::path::Path) -> crate::error::Result<serde_json::Value> {
    let rules = crate::rules::rule_count();
    let tasks = crate::benchmark::tasks().len();
    let engine = Engine::open(root.to_path_buf())?;
    let doctor = engine.doctor()?;
    let tmp = tempfile::tempdir()?;
    let file = tmp.path().join("sample.py");
    std::fs::write(&file, "def add(a,b): return a-b\n")?;
    let gate = Engine::open(tmp.path().into())?;
    let before = gate.inspect("sample.py", None, None, Some("add"))?;
    let hash = before["expected_hash"].as_str().unwrap_or("");
    let invalid = gate
        .patch_exact("sample.py", "a-b", "a+b", "bad", false, None)
        .is_err();
    gate.patch_exact("sample.py", "a-b", "a+b", hash, false, None)?;
    let ok = invalid
        && std::fs::read_to_string(file)?.contains("a+b")
        && crate::adapters::split_sql("select ';'; select 2;").len() == 2
        && crate::syntax::html("<label for='b'>A</label><input id='a'>")?["issues"]
            .as_array()
            .is_some_and(|i| !i.is_empty())
        && crate::profiles::name("gdscript", "func ready():").as_deref() == Some("ready")
        && gate.finish().is_err();
    Ok(serde_json::json!({
        "status": if ok { "PASS" } else { "FAIL" },
        "rules": rules,
        "tasks": tasks,
        "doctor": doctor,
    }))
}
