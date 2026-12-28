//! Fixed local workers. User strings travel as data, never source or shell text.
use crate::{
    engine::Engine,
    exec::{self, RunSpec},
    util, Result, SgError,
};
use serde_json::{json, Value};
use std::{fs, time::Duration};

pub fn pattern(engine: &Engine, args: &Value) -> Result<Value> {
    let name = args["engine"].as_str().unwrap_or("rust");
    let rx = args["target"]
        .as_str()
        .ok_or_else(|| SgError::fail("args", "Missing target regex"))?;
    let sample = args["sample"]
        .as_str()
        .ok_or_else(|| SgError::fail("args", "Missing sample"))?;
    let flags = args["flags"].as_str().unwrap_or("");
    let rep = args["replacement"].as_str();
    let allowed = match name {
        "ecmascript" => "imsu",
        "ruby" => "im",
        "pcre2" => "imsu",
        "posix_bre" | "posix_ere" => "i",
        _ => "ims",
    };
    if flags
        .char_indices()
        .any(|(i, c)| !allowed.contains(c) || flags[..i].contains(c))
    {
        return Err(SgError::fail(
            "flags",
            format!("Unique flags from {allowed} only"),
        ));
    }
    if name == "rust" {
        let flagged = if flags.is_empty() {
            rx.to_owned()
        } else {
            format!("(?{flags}){rx}")
        };
        return crate::syntax::regex(&flagged, sample, rep);
    }
    if rx.len() > 512 || sample.len() > 2048 || rep.is_some_and(|r| r.len() > 64) {
        return Err(SgError::fail("limit","Native worker limits are 512 pattern bytes, 2048 sample bytes and 64 replacement bytes."));
    }
    let posix = matches!(name, "posix_bre" | "posix_ere");
    if rep.is_some() && posix {
        return Err(SgError::unverified(
            "replacement",
            "Replacement is unavailable on this worker.",
        ));
    }
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let mut env = vec![
        (
            "SG_PATTERN".into(),
            json!({"pattern":rx,"sample":sample,"flags":flags,"replacement":rep}).to_string(),
        ),
        ("SG_RX".into(), rx.into()),
        ("SG_FLAGS".into(), flags.into()),
        ("SG_SAMPLE".into(), sample.into()),
        ("GOPROXY".into(), "off".into()),
        ("GOTOOLCHAIN".into(), "local".into()),
        ("GOWORK".into(), "off".into()),
        ("DOTNET_CLI_TELEMETRY_OPTOUT".into(), "1".into()),
        ("DOTNET_NOLOGO".into(), "1".into()),
        ("PYTHONUTF8".into(), "1".into()),
    ];
    if let Some(replacement) = rep {
        env.push(("SG_REPLACE".into(), replacement.into()));
    }
    let (file, source, cmd): (&str, &str, Vec<&str>) = match name {
        "python" => (
            "match.py",
            include_str!("workers/match.py"),
            vec!["python", "-I", "-S", "-X", "utf8", "match.py"],
        ),
        "ecmascript" => (
            "match.js",
            include_str!("workers/match.js"),
            vec!["node", "--max-old-space-size=64", "match.js"],
        ),
        "pcre2" => (
            "match.php",
            include_str!("workers/match.php"),
            vec!["php", "-n", "-d", "memory_limit=32M", "match.php"],
        ),
        "ruby" => (
            "match.rb",
            include_str!("workers/match.rb"),
            vec!["ruby", "--disable-gems", "match.rb"],
        ),
        "java" => (
            "Match.java",
            include_str!("workers/Match.java"),
            vec!["java", "-Xmx96m", "Match.java"],
        ),
        "go" => (
            "match.go",
            include_str!("workers/match.go"),
            vec!["go", "run", "match.go"],
        ),
        "dotnet" => {
            fs::write(
                dir.join("Match.csproj"),
                r#"<Project Sdk="Microsoft.NET.Sdk"><PropertyGroup><TargetFramework>net8.0</TargetFramework><OutputType>Exe</OutputType><UseSharedCompilation>false</UseSharedCompilation></PropertyGroup></Project>"#,
            )?;
            fs::write(
                dir.join("NuGet.Config"),
                "<configuration><packageSources><clear /></packageSources></configuration>",
            )?;
            (
                "Match.cs",
                include_str!("workers/Match.cs"),
                vec![
                    "dotnet",
                    "run",
                    "--project",
                    "Match.csproj",
                    "--no-launch-profile",
                ],
            )
        }
        "posix_bre" | "posix_ere" => {
            if rx.contains(['\r', '\n']) || sample.contains(['\r', '\n']) {
                return Err(SgError::fail(
                    "regex",
                    "POSIX grep worker requires a single line",
                ));
            }
            fs::write(dir.join("expr"), rx)?;
            let mut command = vec![
                "grep",
                "-a",
                "-b",
                "-o",
                if name == "posix_bre" { "-G" } else { "-E" },
            ];
            if flags == "i" {
                command.push("-i");
            }
            command.extend(["-f", "expr", "sample"]);
            ("sample", sample, command)
        }
        _ => return Err(SgError::fail(
            "engine",
            "Use rust, python, ecmascript, pcre2, java, go, ruby, dotnet, posix_bre or posix_ere.",
        )),
    };
    fs::write(dir.join(file), source)?;
    let program = util::which_from_path(cmd[0])
        .ok_or_else(|| SgError::unverified("runtime", "Regex runtime unavailable"))?;
    if util::path_within(&engine.root, &fs::canonicalize(&program)?) {
        return Err(SgError::fail("repo_binary", "Refusing workspace runtime."));
    }
    let seconds = if matches!(name, "go" | "java" | "dotnet") {
        20
    } else {
        2
    };
    let spec = RunSpec {
        argv: cmd.into_iter().map(String::from).collect(),
        cwd: dir.to_path_buf(),
        timeout: Duration::from_millis(engine.policy.command_timeout_ms.min(seconds * 1000)),
        network: false,
        extra_env: env,
        max_output: engine.policy.max_log_bytes.min(32768),
        shell: false,
        hermetic: true,
        cancel: crate::mcp::cancellation().or_else(|| engine.cancel.clone()),
    };
    let receipt = exec::run(dir, &engine.policy, &spec)?;
    if receipt.truncated || receipt.timed_out || receipt.cancelled {
        return Err(SgError::unverified(
            "budget",
            "Native regex worker exceeded budget or was cancelled.",
        ));
    }
    if receipt.exit != Some(0) && !(posix && receipt.exit == Some(1)) {
        return Err(SgError::unverified(
            "regex",
            "Runtime rejected the pattern, flags or worker. Check runtime installation and syntax.",
        ));
    }
    let raw = fs::read(
        dir.join(".slopgate/logs")
            .join(&receipt.id)
            .join("stdout.bin"),
    )?;
    let mut result: Value = if posix {
        let mut spans = vec![];
        for line in String::from_utf8_lossy(&raw).lines().take(9) {
            let (pos, text) = line
                .split_once(':')
                .ok_or_else(|| SgError::unverified("grep", "Unknown grep output"))?;
            let start = pos
                .parse::<usize>()
                .map_err(|_| SgError::unverified("grep", "Missing offset"))?;
            spans.push(vec![[start, start.saturating_add(text.len())]]);
        }
        json!({"matches":spans,"unit":"UTF-8 bytes","selection":"nonempty whole matches only"})
    } else {
        serde_json::from_slice(&raw)
            .map_err(|_| SgError::unverified("worker", "Malformed worker result"))?
    };
    let matches = result["matches"]
        .as_array_mut()
        .ok_or_else(|| SgError::unverified("worker", "Missing matches"))?;
    let more = matches.len() > 8;
    matches.truncate(8);
    result["more"] = json!(more);
    result["engine"] = json!(name);
    if name == "java" && rep.is_some() && !more {
        let bytes = util::read_bytes_limited(&dir.join("replacement.txt"), 262144)?;
        result["replacement"] = json!(std::str::from_utf8(&bytes)
            .map_err(|_| SgError::unverified("worker", "Invalid replacement encoding"))?);
    }
    if let Some(s) = result["replacement"].as_str() {
        let (value, clipped) = util::truncate_budget(&util::redact(s), 256);
        result["replacement"] = json!(value);
        result["clipped"] = json!(clipped);
    }
    Ok(result)
}
