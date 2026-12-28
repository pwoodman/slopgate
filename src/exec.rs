use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::error::{Result, SgError};
use crate::logs::LogStore;
use crate::policy::Policy;
use crate::util::{self, sha256_hex};

#[derive(Debug, Clone)]
pub struct RunSpec {
    pub argv: Vec<String>,
    pub cwd: PathBuf,
    pub timeout: Duration,
    pub network: bool,
    pub extra_env: Vec<(String, String)>,
    pub max_output: u64,
    pub shell: bool,
    pub hermetic: bool,
    pub cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RunReceipt {
    pub schema: u32,
    pub id: String,
    pub argv: Vec<String>,
    pub cwd: String,
    pub exit: Option<i32>,
    pub timed_out: bool,
    pub cancelled: bool,
    pub truncated: bool,
    pub duration_ms: u128,
    pub isolation: String,
    pub network: bool,
    pub hermetic: bool,
    pub hermetic_requested: bool,
    pub network_isolated: bool,
    pub test_passed: Option<u32>,
    pub stdout_preview: String,
    pub stderr_preview: String,
    pub stdout_sha256: String,
    pub stderr_sha256: String,
    pub env_removed: Vec<String>,
    pub runner_hash: String,
    pub environment_hash: String,
    #[serde(skip)]
    pub cases: Option<CaseReport>,
    pub case_digest: Option<String>,
    pub status: String,
}

#[derive(Debug, Default, Clone, serde::Deserialize, Serialize)]
pub struct CaseReport {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changed_lines: Option<LineCoverage>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub sources: std::collections::BTreeMap<String, String>,
    pub ids: Vec<String>,
    pub passed: Vec<String>,
    pub assertions: Vec<String>,
    pub failures: usize,
    pub errors: usize,
    pub skipped: usize,
    pub expected: usize,
    pub unexpected: usize,
    pub version: String,
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct LineCoverage {
    pub eligible: usize,
    pub hit: usize,
    pub missed: Vec<String>,
}

fn sandbox_env() -> Vec<(String, String)> {
    [
        ("HOME", "/tmp/home"),
        ("PATH", "/usr/bin:/bin"),
        ("LANG", "C.UTF-8"),
        ("PYTHONDONTWRITEBYTECODE", "1"),
        ("CARGO_NET_OFFLINE", "true"),
        ("GOPROXY", "off"),
    ]
    .map(|(k, v)| (k.into(), v.into()))
    .to_vec()
}
trait RunnerBackend {
    fn command(&self, program: &Path) -> Result<Command>;
}
struct Isolated {
    _workspace: tempfile::TempDir,
    source: PathBuf,
    output: PathBuf,
}
impl Isolated {
    fn prepare(spec: &RunSpec, policy: &Policy) -> Result<Self> {
        let workspace = tempfile::tempdir()?;
        let source = workspace.path().join("src");
        let output = workspace.path().join("results");
        fs::create_dir(&source)?;
        fs::create_dir(&output)?;
        let snapshot = crate::index::snapshot(&spec.cwd, policy.max_file_bytes)?;
        let mut total = 0u64;
        for f in snapshot.files {
            let name = f.path.rsplit('/').next().unwrap_or_default().to_lowercase();
            if !matches!(f.skipped.as_deref(), Some("hash_only") | None)
                || name.starts_with(".env")
                || matches!(
                    name.as_str(),
                    ".netrc" | ".npmrc" | ".pypirc" | "credentials" | "id_rsa" | "id_ed25519"
                )
                || name.ends_with(".pem")
                || name.ends_with(".key")
            {
                continue;
            }
            total = total.saturating_add(f.bytes);
            if total > 256 * 1024 * 1024 {
                return Err(SgError::unverified(
                    "sandbox",
                    "Sandbox input budget exceeded",
                ));
            }
            let data = util::read_bytes_limited(
                &util::resolve_inside(&spec.cwd, &f.path)?,
                policy.max_file_bytes,
            )?;
            if sha256_hex(&data) != f.hash {
                return Err(SgError::unverified("sandbox", "Sandbox input changed"));
            }
            util::write_trial_file(&util::resolve_inside(&source, &f.path)?, &data)?;
        }
        Ok(Self {
            _workspace: workspace,
            source,
            output,
        })
    }
}
impl RunnerBackend for Isolated {
    fn command(&self, program: &Path) -> Result<Command> {
        let real = fs::canonicalize(program)?;
        if !real.starts_with("/usr") {
            return Err(SgError::unverified(
                "sandbox",
                "Use a system runtime installed under /usr",
            ));
        }
        let mut cmd = Command::new("/usr/bin/bwrap");
        cmd.args([
            "--die-with-parent",
            "--new-session",
            "--unshare-all",
            "--cap-drop",
            "ALL",
            "--ro-bind",
            "/usr",
            "/usr",
            "--proc",
            "/proc",
            "--dev",
            "/dev",
            "--tmpfs",
            "/tmp",
            "--dir",
            "/tmp/home",
        ]);
        for name in ["/bin", "/lib", "/lib64", "/sbin"] {
            if Path::new(name).exists() {
                cmd.args(["--ro-bind", name, name]);
            }
        }
        cmd.arg("--bind")
            .arg(&self.source)
            .arg("/work")
            .arg("--bind")
            .arg(&self.output)
            .arg(&self.output)
            .args(["--chdir", "/work", "--"])
            .arg(program);
        Ok(cmd)
    }
}

pub(crate) fn preflight(root: &Path, policy: &Policy, spec: &RunSpec) -> Result<PathBuf> {
    validate(root, policy, spec)?;
    let program = resolve_program(&spec.argv[0], policy, root)?;
    if util::path_within(root, &fs::canonicalize(&program)?) {
        return Err(SgError::fail(
            "repo_binary",
            "Resolved executable points inside the workspace.",
        ));
    }
    if program
        .extension()
        .and_then(|v| v.to_str())
        .is_some_and(|v| v.eq_ignore_ascii_case("cmd") || v.eq_ignore_ascii_case("bat"))
        && !spec.shell
    {
        return Err(SgError::fail(
            "script_wrapper",
            "Script wrappers require exact approved shell argv.",
        ));
    }
    if policy.runner_backend.is_some()
        && (!cfg!(target_os = "linux")
            || !Path::new("/usr/bin/bwrap").is_file()
            || spec.network
            || spec.shell)
    {
        return Err(SgError::unverified(
            "isolation_unavailable",
            "Bubblewrap requires Linux /usr/bin/bwrap and offline argv without a shell",
        ));
    }
    if policy.adversarial && policy.runner_backend.is_none() {
        return Err(SgError::unverified("isolation_unavailable","Adversarial execution requires an external sandbox with filesystem and network isolation."));
    }
    if (policy.allowed_commands.is_some() || !policy.allow_patterns.is_empty())
        && !policy
            .allowed_commands
            .as_ref()
            .is_some_and(|a| a.contains(&spec.argv))
        && !policy.allow_patterns.iter().any(|p| p.allows(root, spec))
    {
        return Err(SgError::fail(
            "command_denied",
            "Invocation does not match an authorized argv.",
        ));
    }
    if matches!(
        test_runner(&spec.argv),
        Some(
            Runner::Pytest
                | Runner::CTest
                | Runner::DotNet
                | Runner::PHPUnit
                | Runner::RSpec
                | Runner::ExUnit
        )
    ) {
        let conflict = spec.argv.iter().any(|arg| {
            arg.starts_with("--log-junit")
                || arg.starts_with("--format")
                || matches!(arg.as_str(), "-f" | "-o" | "--out" | "--trace")
                || arg.starts_with("--junit")
                || arg.starts_with("--output-junit")
                || arg.starts_with("--logger")
                || arg.starts_with("--results-directory")
                || arg == "--"
        });
        if conflict {
            return Err(SgError::fail(
                "artifact_args",
                "Use the built-in test report without custom report destinations.",
            ));
        }
    }
    Ok(program)
}

pub fn run(root: &Path, policy: &Policy, spec: &RunSpec) -> Result<RunReceipt> {
    run_recorded(root, policy, spec, false)
}
pub(crate) fn run_recorded(
    root: &Path,
    policy: &Policy,
    spec: &RunSpec,
    record: bool,
) -> Result<RunReceipt> {
    run_with_coverage(root, policy, spec, record, None)
}
pub(crate) fn run_with_coverage(
    root: &Path,
    policy: &Policy,
    spec: &RunSpec,
    record: bool,
    coverage: Option<&str>,
) -> Result<RunReceipt> {
    let program = preflight(root, policy, spec)?;
    crate::mcp::progress("Launching command");
    let id = format!("run-{}", util::unique_id()?);
    let store = LogStore::new(root)?;
    let mut writer = store.create(&id, &spec.argv, &spec.cwd.display().to_string())?;
    let (mut env, removed) = sanitized_env(&spec.extra_env);
    if policy.runner_backend.is_some() {
        env = sandbox_env();
    }
    let runner_hash = sha256_hex(&fs::read(&program)?);
    let mut env_key = env.clone();
    env_key.sort();
    let environment_hash = sha256_hex(&serde_json::to_vec(&env_key)?);
    let started = Instant::now();

    let log_dir = root.join(".slopgate/logs").join(&id);
    let sandbox = if policy.runner_backend.is_some() {
        Some(Isolated::prepare(spec, policy)?)
    } else {
        None
    };
    let mut cmd = match &sandbox {
        Some(b) => b.command(&program)?,
        None => Command::new(&program),
    };
    let case_file = sandbox
        .as_ref()
        .map_or_else(|| log_dir.clone(), |s| s.output.clone())
        .join("cases.json");
    let runner = test_runner(&spec.argv);
    let unittest = record && matches!(runner, Some(Runner::Unittest));
    let xml = record
        && matches!(
            runner,
            Some(Runner::Pytest | Runner::CTest | Runner::DotNet | Runner::PHPUnit)
        );
    let report_file = case_file.with_file_name(if matches!(runner, Some(Runner::DotNet)) {
        "report.trx"
    } else {
        "report.xml"
    });
    let rspec = record && matches!(runner, Some(Runner::RSpec));
    let mix = record && matches!(runner, Some(Runner::ExUnit));
    if unittest {
        cmd.args(["-I", "-B", "-c", include_str!("workers/unittest_result.py")])
            .args(&spec.argv[3..]);
    } else {
        if xml && matches!(runner, Some(Runner::Pytest)) && binary(&spec.argv) != "pytest" {
            // Load the installed runner before making project modules importable.
            cmd.args(["-I","-B","-c","import pytest,sys,os; sys.path.insert(0,os.getcwd()); sys.exit(pytest.main(sys.argv[1:]))"])
                .args(&spec.argv[3..]);
        } else {
            cmd.args(&spec.argv[1..]);
        }
        if rspec {
            cmd.args(["--format", "json"]);
        }
        if mix {
            cmd.args([
                "--trace",
                "--no-color",
                "--formatter",
                "ExUnit.CLIFormatter",
            ]);
        }
        if xml {
            match runner {
                Some(Runner::Pytest) => {
                    cmd.arg("--junitxml").arg(&report_file);
                }
                Some(Runner::PHPUnit) => {
                    cmd.arg("--log-junit").arg(&report_file);
                }
                Some(Runner::CTest) => {
                    cmd.arg("--output-junit").arg(&report_file);
                }
                Some(Runner::DotNet) => {
                    cmd.args([
                        "--logger",
                        "trx;LogFileName=report.trx",
                        "--results-directory",
                    ])
                    .arg(
                        report_file.parent().ok_or_else(|| {
                            SgError::internal("report", "Missing report directory")
                        })?,
                    );
                }
                _ => {}
            }
        }
    }
    cmd.current_dir(&spec.cwd)
        .env_clear()
        .envs(env.iter().cloned())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if unittest {
        cmd.env("SG_CASE_REPORT", &case_file);
        cmd.env_remove("SG_COVERAGE_INPUTS");
        if let Some(inputs) = coverage {
            cmd.env("SG_COVERAGE_INPUTS", inputs);
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::{CREATE_NEW_PROCESS_GROUP, CREATE_SUSPENDED};
        cmd.creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_SUSPENDED);
    }
    let mut child = cmd
        .spawn()
        .map_err(|err| SgError::fail("spawn", err.to_string()))?;
    let pid = child.id();
    #[cfg(windows)]
    let job = {
        use std::os::windows::{io::AsRawHandle, process::ChildExt};
        use windows_sys::Win32::System::Threading::ResumeThread;
        // No user instructions run until the process is inside our kill-on-close job.
        let assigned = assign_job(&child);
        if assigned.is_none()
            || unsafe { ResumeThread(child.main_thread_handle().as_raw_handle()) } != 1
        {
            let _ = child.kill();
            let _ = child.wait();
            return Err(SgError::unverified(
                "containment",
                "Cannot start the suspended child in a job object.",
            ));
        }
        assigned
    };
    #[cfg(windows)]
    let isolation = "job_object";
    #[cfg(unix)]
    let isolation = "process_group";
    #[cfg(not(any(windows, unix)))]
    let isolation = "none";
    let isolation = if sandbox.is_some() {
        "bubblewrap"
    } else {
        isolation
    };
    if policy.adversarial && isolation == "none" {
        let _ = child.kill();
        let _ = child.wait();
        return Err(SgError::unverified(
            "isolation_unavailable",
            "adversarial mode requires an enforced process tree and this platform did not provide one",
        ));
    }

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| SgError::internal("pipe", "stdout"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| SgError::internal("pipe", "stderr"))?;
    let (tx_out, rx_out) = mpsc::sync_channel::<Vec<u8>>(32);
    let (tx_err, rx_err) = mpsc::sync_channel::<Vec<u8>>(32);
    thread::spawn(move || pump(stdout, tx_out));
    thread::spawn(move || pump(stderr, tx_err));

    let mut stdout_raw = Vec::new();
    let mut stderr_raw = Vec::new();
    let mut stdout_extra = 0u64;
    let mut stderr_extra = 0u64;
    let mut timed_out = false;
    let mut cancelled = false;
    let mut tick = Duration::from_secs(2);
    let exit = loop {
        if started.elapsed() >= tick {
            crate::mcp::progress(&format!("Command running for {}s", tick.as_secs()));
            tick += Duration::from_secs(2);
        }
        pull(&rx_out, &mut stdout_raw, spec.max_output, &mut stdout_extra);
        pull(&rx_err, &mut stderr_raw, spec.max_output, &mut stderr_extra);
        match child.try_wait() {
            Ok(Some(status)) => break status.code(),
            Ok(None) => {}
            Err(err) => return Err(SgError::internal("wait", err.to_string())),
        }
        if started.elapsed() > spec.timeout {
            timed_out = true;
            terminate_tree(pid, &mut child);
            #[cfg(windows)]
            terminate_job(job.as_ref());
            break None;
        }
        if spec
            .cancel
            .as_ref()
            .is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Relaxed))
        {
            cancelled = true;
            terminate_tree(pid, &mut child);
            #[cfg(windows)]
            terminate_job(job.as_ref());
            break None;
        }
        thread::sleep(Duration::from_millis(
            if started.elapsed().as_millis() < 100 {
                3
            } else {
                12
            },
        ));
    };
    let mut drained = false;
    for _ in 0..20 {
        let out_done = pull(&rx_out, &mut stdout_raw, spec.max_output, &mut stdout_extra);
        let err_done = pull(&rx_err, &mut stderr_raw, spec.max_output, &mut stderr_extra);
        if out_done && err_done {
            drained = true;
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    let truncated = !drained || stdout_extra > 0 || stderr_extra > 0;
    if truncated {
        writer.mark_truncated();
    }
    writer.write(
        "stdout",
        &stdout_raw,
        spec.max_output.saturating_add(stdout_raw.len() as u64),
    )?;
    writer.write(
        "stderr",
        &stderr_raw,
        spec.max_output.saturating_add(stderr_raw.len() as u64),
    )?;
    if truncated {
        writer.write(
            "stderr",
            b"\n[SLOPGATE_LOG_TRUNCATED]\n",
            spec.max_output.saturating_add(64),
        )?;
    }
    if timed_out {
        let _ = writer.write(
            "stderr",
            b"\n[SLOPGATE_TIMEOUT]\n",
            spec.max_output.saturating_add(64),
        );
    }
    if cancelled {
        let _ = writer.write(
            "stderr",
            b"\n[SLOPGATE_CANCELLED]\n",
            spec.max_output.saturating_add(64),
        );
    }
    writer.environment_hash = environment_hash.clone();
    let meta = writer.finish(exit, timed_out, isolation)?;
    let empty_selection = exit == Some(5)
        && match test_runner(&spec.argv) {
            Some(Runner::Unittest) => String::from_utf8_lossy(&stderr_raw)
                .trim_end()
                .ends_with("NO TESTS RAN"),
            Some(Runner::Pytest) => String::from_utf8_lossy(&stdout_raw).contains("no tests ran"),
            _ => false,
        };
    let status = if empty_selection || timed_out || cancelled || truncated || meta.truncated {
        "UNVERIFIED"
    } else if exit == Some(0) {
        "PASS"
    } else {
        "FAIL"
    };
    #[cfg(windows)]
    drop(job);
    if [&case_file, &report_file]
        .iter()
        .any(|p| util::is_reparse_or_symlink(p) || p.exists() && !p.is_file())
    {
        return Err(SgError::unverified("sandbox", "Unsafe report path"));
    }
    let artifact = if unittest {
        util::read_bytes_limited(&case_file, 4 * 1024 * 1024).ok()
    } else if xml {
        let data = util::read_bytes_limited(&report_file, 8 * 1024 * 1024).ok();
        if let Some(bytes) = data.as_ref() {
            if let Some(parsed) =
                crate::artifacts::parse(bytes, matches!(runner, Some(Runner::DotNet)))
            {
                let normalized = serde_json::to_vec(&parsed)?;
                util::atomic_write(&case_file, &normalized)?;
                Some(normalized)
            } else {
                None
            }
        } else {
            None
        }
    } else if rspec || mix {
        let parsed = if rspec {
            crate::artifacts::rspec(&stdout_raw)
        } else {
            crate::artifacts::exunit(&stdout_raw)
        };
        if let Some(report) = parsed {
            let b = serde_json::to_vec(&report)?;
            util::atomic_write(&case_file, &b)?;
            Some(b)
        } else {
            None
        }
    } else if record {
        if let Some(report) =
            crate::native::parse(&spec.argv, &stdout_raw, &stderr_raw).filter(|r| {
                if !matches!(runner, Some(Runner::Java)) {
                    return true;
                }
                let file = &spec.argv[2];
                crate::native::java_assertion(&spec.cwd, file).is_some_and(|line| {
                    r.failures == 0
                        || String::from_utf8_lossy(&stderr_raw)
                            .lines()
                            .nth(1)
                            .is_some_and(|s| s.trim_end().ends_with(&format!("({file}:{line})")))
                })
            })
        {
            let bytes = serde_json::to_vec(&report)?;
            util::atomic_write(&case_file, &bytes)?;
            Some(bytes)
        } else {
            None
        }
    } else {
        None
    };
    if sandbox.is_some() {
        if let Some(b) = &artifact {
            util::atomic_write(&log_dir.join("cases.json"), b)?;
        }
    }
    let cases: Option<CaseReport> = artifact
        .as_ref()
        .and_then(|v| serde_json::from_slice(v).ok());
    let count = if empty_selection {
        Some(0)
    } else if rspec && status == "PASS" {
        cases
            .as_ref()
            .and_then(|c| u32::try_from(c.passed.len()).ok())
    } else if status == "PASS" {
        test_count(&spec.argv, &stdout_raw, &stderr_raw)
    } else {
        None
    };
    let mismatch =
        (unittest || xml || rspec || mix || record && crate::native::supported(&spec.argv))
            && status == "PASS"
            && !cases.as_ref().is_some_and(|c| {
                c.failures == 0
                    && c.errors == 0
                    && c.expected == 0
                    && c.unexpected == 0
                    && c.ids.len() == c.passed.len() + c.skipped
                    && c.ids
                        .iter()
                        .collect::<std::collections::BTreeSet<_>>()
                        .len()
                        == c.ids.len()
                    && count == u32::try_from(c.passed.len()).ok()
            });
    let status = if mismatch
        || (record && runner.is_some() && status == "PASS" && count.unwrap_or(0) == 0)
    {
        "UNVERIFIED"
    } else {
        status
    };
    Ok(RunReceipt {
        schema: 1,
        id: meta.id,
        argv: spec.argv.clone(),
        cwd: spec.cwd.display().to_string(),
        exit,
        timed_out,
        cancelled,
        truncated: truncated || meta.truncated,
        duration_ms: started.elapsed().as_millis(),
        isolation: isolation.to_string(),
        network: spec.network,
        hermetic: false,
        hermetic_requested: spec.hermetic,
        network_isolated: sandbox.is_some(),
        test_passed: if mismatch { None } else { count },
        stdout_preview: preview(&stdout_raw),
        stderr_preview: preview(&stderr_raw),
        stdout_sha256: sha256_hex(&stdout_raw),
        stderr_sha256: sha256_hex(&stderr_raw),
        env_removed: removed,
        runner_hash,
        environment_hash,
        cases,
        case_digest: artifact.map(|data| sha256_hex(&data)),
        status: status.into(),
    })
}

#[derive(Debug, Clone, Copy)]
pub enum Runner {
    Java,
    Cargo,
    Pytest,
    Unittest,
    Node,
    Go,
    CTest,
    DotNet,
    PHPUnit,
    RSpec,
    ExUnit,
    Prove,
}

/// Cargo's selector ends at "--". A flag passed through to the test
/// executable must never excuse a failed suite.
pub(crate) fn compile_only(argv: &[String]) -> bool {
    binary(argv) == "cargo"
        && argv.get(1).is_some_and(|s| s == "test")
        && argv
            .iter()
            .skip(2)
            .take_while(|s| *s != "--")
            .any(|s| s == "--no-run")
}

pub(crate) fn binary(argv: &[String]) -> &str {
    let name = argv
        .first()
        .and_then(|a| a.rsplit(['\\', '/']).next())
        .unwrap_or("");
    name.strip_suffix(".exe")
        .or_else(|| name.strip_suffix(".EXE"))
        .unwrap_or(name)
}
pub fn test_runner(argv: &[String]) -> Option<Runner> {
    let mut args: Vec<_> = argv.iter().map(String::as_str).collect();
    if let Some(a) = args.first_mut() {
        *a = binary(argv);
    }
    match args.as_slice() {
        ["node", "--test", rest @ ..]
            if rest.iter().all(|v| {
                !v.starts_with('-')
                    || v.starts_with("--test-name-pattern=")
                    || *v == "--test-reporter=tap"
            }) =>
        {
            Some(Runner::Node)
        }
        ["go", "test", rest @ ..]
            if rest.contains(&"-json")
                && !rest
                    .iter()
                    .any(|v| v.starts_with("-list") || v.starts_with("-exec") || *v == "-c") =>
        {
            Some(Runner::Go)
        }
        ["ctest", rest @ ..]
            if !rest.iter().any(|v| {
                v.starts_with("-N") || v.starts_with("--show-only") || v.starts_with("-S")
            }) =>
        {
            Some(Runner::CTest)
        }
        ["dotnet", "test", rest @ ..] if !rest.contains(&"--list-tests") => Some(Runner::DotNet),
        ["phpunit", ..] => Some(Runner::PHPUnit),
        ["rspec", rest @ ..] if !rest.contains(&"--dry-run") => Some(Runner::RSpec),
        ["mix", "test", ..] => Some(Runner::ExUnit),
        ["prove", ..] => Some(Runner::Prove),
        ["java", "-ea", _] if crate::native::supported(argv) => Some(Runner::Java),
        ["cargo", "test", ..] if !compile_only(argv) => Some(Runner::Cargo),
        ["pytest", ..] | ["python" | "python3", "-m", "pytest", ..] => Some(Runner::Pytest),
        ["python" | "python3", "-m", "unittest", ..] => Some(Runner::Unittest),
        _ => None,
    }
}

// Read complete runner output, never a clipped preview or a generic exit code.
fn test_count(argv: &[String], out: &[u8], err: &[u8]) -> Option<u32> {
    let stdout = String::from_utf8_lossy(out);
    match test_runner(argv)? {
        Runner::Java => u32::try_from(crate::native::parse(argv, out, err)?.passed.len()).ok(),
        Runner::Go => {
            let mut started = std::collections::BTreeSet::new();
            let mut packages = std::collections::BTreeSet::new();
            let mut tests = std::collections::BTreeSet::new();
            let mut running = std::collections::BTreeSet::new();
            for line in stdout.lines() {
                let v: serde_json::Value = serde_json::from_str(line).ok()?;
                if v["Output"]
                    .as_str()
                    .is_some_and(|s| s.trim_end().ends_with("(cached)"))
                {
                    return None;
                }
                let pkg = v["Package"].as_str()?.to_owned();
                let name = v["Test"].as_str();
                match (v["Action"].as_str()?, name) {
                    ("start", None) => {
                        started.insert(pkg);
                    }
                    ("pass" | "skip", None) => {
                        packages.insert(pkg);
                    }
                    ("run", Some(id)) => {
                        running.insert((pkg, id.to_owned()));
                    }
                    ("pass" | "skip", Some(id)) => {
                        let key = (pkg, id.to_owned());
                        if !running.remove(&key) {
                            return None;
                        }
                        if v["Action"] == "pass" {
                            tests.insert(key);
                        }
                    }
                    ("output" | "pause" | "cont" | "bench", _) => {}
                    _ => return None,
                }
            }
            if started.is_empty()
                || packages != started
                || !running.is_empty()
                || tests.iter().any(|(p, _)| !packages.contains(p))
            {
                return None;
            }
            u32::try_from(tests.len()).ok()
        }
        Runner::Node => {
            let mut stats = std::collections::BTreeMap::new();
            for line in stdout.lines() {
                let Some(line) = line
                    .strip_prefix("# ")
                    .or_else(|| line.strip_prefix("\u{2139} "))
                else {
                    continue;
                };
                let Some((k, v)) = line.trim().split_once(' ') else {
                    continue;
                };
                if matches!(
                    k,
                    "tests" | "pass" | "fail" | "cancelled" | "skipped" | "todo"
                ) && stats.insert(k, v.parse::<u32>().ok()?).is_some()
                {
                    return None;
                }
            }
            let passed = *stats.get("pass")?;
            if *stats.get("fail")? != 0
                || *stats.get("cancelled")? != 0
                || passed
                    .checked_add(*stats.get("skipped")?)?
                    .checked_add(*stats.get("todo")?)?
                    != *stats.get("tests")?
            {
                return None;
            }
            Some(passed)
        }
        Runner::CTest => {
            if stdout.contains("***Not Run")
                || stdout.contains("***Skipped")
                || stdout.contains("DISABLED")
            {
                return None;
            }
            let n = summary_count(
                &stdout,
                r"(?m)^100% tests passed(?:, 0 tests failed)? out of (\d+)\s*$",
            )?;
            (stdout
                .lines()
                .filter(|l| l.contains("Test #") && l.contains("Passed"))
                .count()
                == n as usize)
                .then_some(n)
        }
        Runner::DotNet => summary_count(
            &stdout,
            r"(?m)^Passed!\s+- Failed:\s*0, Passed:\s*(\d+), Skipped:\s*\d+, Total:\s*\d+,",
        ),
        Runner::PHPUnit => summary_count(
            &stdout,
            r"(?m)^OK \((\d+) tests?, [1-9]\d* assertions?\)\s*$",
        ),
        Runner::RSpec => summary_count(&stdout, r"(?m)^(\d+) examples?, 0 failures?\s*$"),
        Runner::ExUnit => summary_count(&stdout, r"(?m)^(\d+) tests?, 0 failures?\s*$"),
        Runner::Prove => {
            // A plain prove summary counts SKIP and TODO as tests. Verify
            // verbose TAP evidence before counting any successful assertion.
            if !stdout.trim_end().ends_with("Result: PASS") {
                return None;
            }
            let total = summary_count(&stdout, r"(?m)^Files=\d+, Tests=(\d+),")?;
            let mut passed = 0u32;
            for line in stdout.lines() {
                if line.starts_with("not ok") {
                    return None;
                }
                if line == "ok"
                    || line.starts_with("ok ")
                        && !line[3..].starts_with(|c: char| c.is_ascii_digit())
                {
                    continue;
                }
                if line.starts_with("ok ") && !line.contains('#') {
                    passed = passed.checked_add(1)?;
                }
            }
            (passed == total).then_some(passed)
        }
        Runner::Cargo => {
            if argv.iter().any(|arg| {
                matches!(
                    arg.as_str(),
                    "--no-run" | "--list" | "--nocapture" | "--no-capture" | "--show-output"
                )
            }) {
                return None;
            }
            let re = regex::Regex::new(r"^test result: ok\. (\d+) passed; 0 failed;").ok()?;
            let mut sum = None;
            for line in stdout
                .lines()
                .filter(|line| line.starts_with("test result:"))
            {
                let count = re.captures(line)?[1].parse::<u32>().ok()?;
                sum = Some(count.checked_add(sum.unwrap_or(0))?);
            }
            sum
        }
        Runner::Pytest => {
            if argv
                .iter()
                .any(|arg| matches!(arg.as_str(), "--collect-only" | "--co" | "--collect"))
            {
                return None;
            }
            let line = stdout
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())?
                .trim_matches(['=', ' ']);
            let re = regex::Regex::new(
                r"^(\d+) passed(?:, \d+ (?:skipped|deselected|xfailed|warnings?))* in [\d.]+s$",
            )
            .ok()?;
            re.captures(line)?[1].parse().ok()
        }
        Runner::Unittest => {
            let stderr = String::from_utf8_lossy(err);
            let re = regex::Regex::new(
                r"(?:^|\n)Ran (\d+) tests? in [\d.]+s\r?\n\r?\nOK(?: \(skipped=(\d+)\))?$",
            )
            .ok()?;
            let caps = re.captures(stderr.trim_end())?;
            let total = caps[1].parse::<u32>().ok()?;
            total.checked_sub(caps.get(2).map_or(Some(0), |m| m.as_str().parse().ok())?)
        }
    }
}

fn summary_count(output: &str, pattern: &str) -> Option<u32> {
    let re = regex::Regex::new(pattern).ok()?;
    let mut n = 0u32;
    let mut found = false;
    for cap in re.captures_iter(output) {
        n = n.checked_add(cap[1].parse::<u32>().ok()?)?;
        found = true;
    }
    found.then_some(n)
}

fn pump(mut pipe: impl Read + Send, tx: mpsc::SyncSender<Vec<u8>>) {
    let mut buf = [0u8; 4096];
    loop {
        match pipe.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if tx.send(buf[..n].to_vec()).is_err() {
                    break;
                }
            }
        }
    }
}

fn pull(rx: &mpsc::Receiver<Vec<u8>>, buf: &mut Vec<u8>, quota: u64, extra: &mut u64) -> bool {
    for _ in 0..256 {
        let chunk = match rx.try_recv() {
            Ok(chunk) => chunk,
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(mpsc::TryRecvError::Disconnected) => return true,
        };
        if quota == 0 {
            buf.extend_from_slice(&chunk);
            continue;
        }
        if (buf.len() as u64) >= quota {
            *extra += chunk.len() as u64;
            continue;
        }
        let room = (quota as usize).saturating_sub(buf.len());
        let take = room.min(chunk.len());
        buf.extend_from_slice(&chunk[..take]);
        *extra += (chunk.len() - take) as u64;
    }
    false
}

fn preview(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let clean = util::redact(&text);
    if clean.len() <= 2400 {
        return clean;
    }
    let mut head = 1200;
    let mut tail = clean.len() - 1200;
    while !clean.is_char_boundary(head) {
        head -= 1;
    }
    while !clean.is_char_boundary(tail) {
        tail += 1;
    }
    format!(
        "{}\n[... read_log for more ...]\n{}",
        &clean[..head],
        &clean[tail..]
    )
}

fn validate(root: &Path, policy: &Policy, spec: &RunSpec) -> Result<()> {
    if spec.max_output == 0 || spec.timeout.is_zero() {
        return Err(SgError::fail("limits", "Execution needs nonzero limits"));
    }
    if spec.argv.is_empty() || spec.argv.iter().any(|arg| arg.contains('\0')) {
        return Err(SgError::fail(
            "argv",
            "argv must be a non-empty list without NUL",
        ));
    }
    if spec.argv.first().is_some_and(|a| {
        matches!(
            Path::new(a)
                .file_stem()
                .and_then(|v| v.to_str())
                .unwrap_or("")
                .to_lowercase()
                .as_str(),
            "bash" | "sh" | "pwsh" | "powershell" | "cmd" | "zsh" | "fish" | "dash" | "wsl"
        )
    }) && !spec.shell
    {
        return Err(SgError::fail(
            "shell_disabled",
            "Use an explicitly approved shell invocation.",
        ));
    }
    if spec.shell {
        if !policy.shell_approved {
            return Err(SgError::fail(
                "shell_disabled",
                "shell execution is disabled; pass structured argv",
            ));
        }
        if spec.argv.iter().any(|a| a.contains(['\n', '\r'])) {
            return Err(SgError::fail(
                "shell_argv",
                "Shell argv cannot contain newlines.",
            ));
        }
        let hash = sha256_hex(spec.argv.join("\n").as_bytes());
        if policy.shell_script_sha256.as_deref() != Some(hash.as_str()) {
            return Err(SgError::fail(
                "shell_unapproved",
                "shell script hash is not the approved one",
            ));
        }
    }
    if spec.network && policy.adversarial {
        return Err(SgError::fail(
            "network_denied",
            "adversarial mode refuses network",
        ));
    }
    let cwd = fs::canonicalize(&spec.cwd).unwrap_or(spec.cwd.clone());
    let root = fs::canonicalize(root).unwrap_or(root.to_path_buf());
    if !util::path_within(&root, &cwd) {
        return Err(SgError::fail(
            "cwd_escape",
            "command cwd must stay inside the workspace",
        ));
    }
    Ok(())
}

fn resolve_program(argv0: &str, policy: &Policy, root: &Path) -> Result<PathBuf> {
    if argv0.contains(['/', '\\']) && !Path::new(argv0).is_absolute() {
        return Err(SgError::fail(
            "relative_program",
            "relative program paths are rejected",
        ));
    }
    let file_name = Path::new(argv0)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| argv0.to_string());
    let stem = match file_name.rsplit_once('.') {
        Some((name, ext)) if ext.eq_ignore_ascii_case("exe") => name.to_string(),
        _ => file_name.clone(),
    };
    let allowed = policy
        .binaries
        .iter()
        .any(|bin| bin.eq_ignore_ascii_case(&stem) || bin.eq_ignore_ascii_case(&file_name));
    if !allowed {
        return Err(SgError::fail(
            "not_allowlisted",
            format!("{file_name} is not on the trusted binary allowlist"),
        ));
    }
    if Path::new(argv0).is_absolute() {
        let abs = PathBuf::from(argv0);
        if util::path_within(root, &abs) {
            return Err(SgError::fail(
                "repo_binary",
                "refusing to execute a binary inside the workspace",
            ));
        }
        let listed = policy
            .extra_binary_paths
            .iter()
            .any(|p| paths_eq(Path::new(p), &abs));
        if listed || same_as_path_hit(&stem, &abs) {
            return Ok(abs);
        }
        return Err(SgError::fail(
            "untrusted_path",
            "absolute program path does not match PATH resolution",
        ));
    }
    let found = util::which_from_path(&stem)
        .or_else(|| util::which_from_path(&file_name))
        .ok_or_else(|| {
            SgError::unverified(
                "binary_missing",
                format!("{stem} is allowlisted but not installed"),
            )
        })?;
    if util::path_within(root, &found) {
        return Err(SgError::fail(
            "repo_binary",
            "resolved binary is inside the workspace",
        ));
    }
    let name = found.file_name().and_then(|s| s.to_str()).unwrap_or("");
    let lower = name.to_ascii_lowercase();
    if (lower.ends_with(".cmd") || lower.ends_with(".bat")) && !policy.shell_approved {
        return Err(SgError::fail(
            "script_wrapper",
            format!("refusing script wrapper {name} without approved shell mode"),
        ));
    }
    Ok(found)
}

pub(crate) fn suite_env() -> Vec<(String, String)> {
    vec![("PYTHONDONTWRITEBYTECODE".into(), "1".into())]
}

/// Bind acceptance to the actual executable bytes and the same effective child environment.
/// Do not run project code or start a version subprocess while inspecting evidence.
pub(crate) fn context_key(root: &Path, policy: &Policy, program: &str) -> Result<(String, String)> {
    use sha2::{Digest, Sha256};
    let file = resolve_program(program, policy, root)?;
    if util::path_within(root, &fs::canonicalize(&file)?) {
        return Err(SgError::fail(
            "repo_binary",
            "Executable resolves inside the project",
        ));
    }
    let mut digest = Sha256::new();
    std::io::copy(&mut fs::File::open(file)?, &mut digest)?;
    let (mut env, _) = sanitized_env(&suite_env());
    if policy.runner_backend.is_some() {
        env = sandbox_env();
    }
    env.sort();
    Ok((
        format!(
            "{}-{}:{:x}",
            std::env::consts::OS,
            std::env::consts::ARCH,
            digest.finalize()
        ),
        format!("env:{}", sha256_hex(&serde_json::to_vec(&env)?)),
    ))
}

fn same_as_path_hit(stem: &str, abs: &Path) -> bool {
    util::which_from_path(stem).is_some_and(|found| paths_eq(&found, abs))
}

fn paths_eq(left: &Path, right: &Path) -> bool {
    let a = fs::canonicalize(left).unwrap_or_else(|_| left.to_path_buf());
    let b = fs::canonicalize(right).unwrap_or_else(|_| right.to_path_buf());
    #[cfg(windows)]
    {
        a.to_string_lossy()
            .eq_ignore_ascii_case(&b.to_string_lossy())
    }
    #[cfg(not(windows))]
    {
        a == b
    }
}

fn sanitized_env(extra: &[(String, String)]) -> (Vec<(String, String)>, Vec<String>) {
    const KEEP: &[&str] = &[
        "PATH",
        "PATHEXT",
        "SYSTEMROOT",
        "SYSTEMDRIVE",
        "WINDIR",
        "COMSPEC",
        "TEMP",
        "TMP",
        "HOME",
        "USERPROFILE",
        "HOMEDRIVE",
        "HOMEPATH",
        "LANG",
        "LC_ALL",
        "LC_CTYPE",
        "TZ",
        "CARGO_HOME",
        "RUSTUP_HOME",
        "RUSTUP_TOOLCHAIN",
        "GOPATH",
        "GOROOT",
        "JAVA_HOME",
        "DOTNET_ROOT",
        "DOTNET_CLI_HOME",
        "PROGRAMFILES",
        "PROGRAMFILES(X86)",
        "PROGRAMDATA",
        "LOCALAPPDATA",
        "APPDATA",
        "USER",
        "USERNAME",
        "SHELL",
        "TERM",
        "PROCESSOR_ARCHITECTURE",
        "NUMBER_OF_PROCESSORS",
        "OS",
    ];
    let mut removed = Vec::new();
    let mut kept = Vec::new();
    for (key, value) in std::env::vars() {
        let upper = key.to_ascii_uppercase();
        let secretish = upper.contains("SECRET")
            || upper.contains("TOKEN")
            || upper.contains("PASSWORD")
            || upper.contains("PASSWD")
            || upper.contains("API_KEY")
            || upper.contains("APIKEY")
            || upper.contains("CREDENTIAL")
            || upper.starts_with("AWS_")
            || upper.contains("PRIVATE_KEY");
        if secretish {
            removed.push(key);
            continue;
        }
        if KEEP.iter().any(|keep| keep.eq_ignore_ascii_case(&key)) {
            kept.push((key, value));
        }
    }
    for (key, value) in extra {
        if key.to_ascii_uppercase().starts_with("SLOPGATE_") {
            continue;
        }
        kept.retain(|(existing, _)| !existing.eq_ignore_ascii_case(key));
        kept.push((key.clone(), value.clone()));
    }
    kept.push(("SLOPGATE_RUN".into(), "1".into()));
    (kept, removed)
}

fn terminate_tree(pid: u32, child: &mut Child) {
    #[cfg(unix)]
    unsafe {
        libc::kill(-(pid as i32), libc::SIGKILL);
    }
    #[cfg(not(unix))]
    let _ = pid;
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(windows)]
struct WinJob(windows_sys::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl Drop for WinJob {
    fn drop(&mut self) {
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.0) };
    }
}

#[cfg(windows)]
fn assign_job(child: &Child) -> Option<WinJob> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return None;
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let set = SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const _,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        );
        if set == 0 {
            CloseHandle(job);
            return None;
        }
        let assigned = AssignProcessToJobObject(job, child.as_raw_handle());
        if assigned == 0 {
            CloseHandle(job);
            return None;
        }
        Some(WinJob(job))
    }
}

#[cfg(windows)]
fn terminate_job(job: Option<&WinJob>) {
    if let Some(job) = job {
        unsafe { windows_sys::Win32::System::JobObjects::TerminateJobObject(job.0, 1) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sandbox_copies_text_inputs_and_excludes_secrets_and_binaries() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir(root.join("pkg")).unwrap();
        fs::write(root.join("pkg/code.py"), b"n = 42\n").unwrap();
        fs::write(root.join("pkg/.env.local"), b"private").unwrap();
        fs::write(root.join("data.bin"), [0, 1, 2]).unwrap();
        let spec = RunSpec {
            argv: vec!["python".into()],
            cwd: root.to_owned(),
            timeout: Duration::from_secs(1),
            network: false,
            extra_env: vec![],
            max_output: 1024,
            shell: false,
            hermetic: true,
            cancel: None,
        };
        let copy = Isolated::prepare(&spec, &Policy::default()).unwrap();
        let dest = copy.source.join("pkg/code.py");
        assert_eq!(fs::read(&dest).unwrap(), b"n = 42\n");
        assert!(util::write_trial_file(&dest, b"other").is_err());
        assert!(!copy.source.join("pkg/.env.local").exists());
        assert!(!copy.source.join("data.bin").exists());
        fs::write(dest, b"modified").unwrap();
        assert_eq!(fs::read(root.join("pkg/code.py")).unwrap(), b"n = 42\n");
    }

    #[test]
    fn cargo_compilation_does_not_count_as_test_execution() {
        let mut args = vec![
            "cargo".into(),
            "test".into(),
            "--locked".into(),
            "--no-run".into(),
        ];
        assert!(compile_only(&args));
        assert!(test_runner(&args).is_none());
        assert_eq!(
            test_count(&args, b"test result: ok. 3 passed; 0 failed;", b""),
            None
        );
        args.insert(3, "--".into());
        assert!(!compile_only(&args));
        assert!(matches!(test_runner(&args), Some(Runner::Cargo)));
    }

    #[test]
    fn count_only_recognized_runner_summaries() {
        let cargo = vec!["cargo".into(), "test".into()];
        assert_eq!(test_count(&cargo,b"test result: ok. 3 passed; 0 failed; 1 ignored\ntest result: ok. 0 passed; 0 failed; 0 ignored\n",b""),Some(3));
        assert_eq!(
            test_count(&cargo, b"test result: ok. 3 passed; 1 failed;", b""),
            None
        );
        let pytest = vec!["pytest".into()];
        assert_eq!(
            test_count(&pytest, b"=== 4 passed, 2 skipped in 0.12s ===\n", b""),
            Some(4)
        );
        assert_eq!(
            test_count(&pytest, b"4 passed in 0.12s\n1 failed\n", b""),
            None
        );
        assert_eq!(
            test_count(
                &["pytest".into(), "--collect-only".into()],
                b"1 passed in 1s",
                b""
            ),
            None
        );
        assert_eq!(
            test_count(
                &["python".into(), "-m".into(), "unittest".into()],
                b"",
                b"Ran 2 tests in 0.010s\n\nOK (skipped=2)\n"
            ),
            Some(0)
        );
    }

    #[test]
    fn prove_counts_only_confirmed_tap() {
        let argv = vec!["prove".into(), "-vl".into()];
        let summary = "Files=1, Tests=1, 1 wallclock secs\nResult: PASS\n";
        assert_eq!(test_count(&argv, summary.as_bytes(), b""), None);
        assert_eq!(
            test_count(&argv, format!("ok 1 # skip\n{summary}").as_bytes(), b""),
            None
        );
        assert_eq!(
            test_count(&argv, format!("ok 1 - name\nok\n{summary}").as_bytes(), b""),
            Some(1)
        );
    }

    #[test]
    fn rejects_shell_and_unknown_binary() {
        let root = std::env::temp_dir().join(format!("sg-exec-{}", std::process::id()));
        let _ = fs::create_dir_all(&root);
        let policy = Policy::default();
        let spec = RunSpec {
            argv: vec!["definitely-not-a-real-tool".into()],
            cwd: root.clone(),
            timeout: Duration::from_secs(2),
            network: false,
            extra_env: vec![],
            max_output: 1024,
            shell: false,
            hermetic: true,
            cancel: None,
        };
        let err = run(&root, &policy, &spec).unwrap_err();
        assert!(err.code == "not_allowlisted" || err.code == "binary_missing");
        let spec = RunSpec {
            shell: true,
            argv: vec!["cargo".into(), "test".into()],
            ..spec
        };
        let err = run(&root, &policy, &spec).unwrap_err();
        assert_eq!(err.code, "shell_disabled");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn sanitized_env_drops_token() {
        std::env::set_var("SLOPGATE_TEST_TOKEN", "abc");
        let (_kept, removed) = sanitized_env(&[]);
        assert!(removed.iter().any(|key| key == "SLOPGATE_TEST_TOKEN"));
        std::env::remove_var("SLOPGATE_TEST_TOKEN");
    }
}
