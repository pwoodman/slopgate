use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{Result, SgError};
use crate::util::{self, sha256_hex};

pub const SCHEMA: u32 = 1;

/// Only the external operator may define independent acceptance evidence.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AcceptanceTest {
    pub requirements: Vec<String>,
    pub argv: Vec<String>,
    pub files: std::collections::BTreeMap<String, String>,
    pub cases: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandPattern {
    pub prefix: Vec<String>,
    pub cwd: String,
    #[serde(default)]
    pub flags: Vec<String>,
    #[serde(default)]
    pub test_dir: Option<String>,
}
impl CommandPattern {
    pub fn allows(&self, root: &Path, spec: &crate::exec::RunSpec) -> bool {
        if spec.shell
            || spec.network
            || self.prefix.is_empty()
            || !spec.argv.starts_with(&self.prefix)
            || crate::exec::test_runner(&spec.argv).is_none()
        {
            return false;
        }
        let Ok(cwd) = util::resolve_inside(root, &self.cwd) else {
            return false;
        };
        if std::fs::canonicalize(&spec.cwd).ok().as_ref() != Some(&cwd) {
            return false;
        }
        let mut args = spec.argv[self.prefix.len()..].iter();
        while let Some(a) = args.next() {
            if a.starts_with('-') {
                if !self.flags.contains(a)
                    || !matches!(
                        a.as_str(),
                        "-x" | "-q"
                            | "-v"
                            | "-k"
                            | "--maxfail=1"
                            | "--tb=short"
                            | "--verbose"
                            | "--quiet"
                            | "--nocapture"
                            | "--fail-fast"
                    )
                {
                    return false;
                }
                if a == "-k" && !args.next().is_some_and(|v| selector(v)) {
                    return false;
                }
            } else {
                let Some(dir) = &self.test_dir else {
                    return false;
                };
                if a.starts_with(['@', '/'])
                    || a.split('/')
                        .any(|x| matches!(x, "" | "." | ".." | ".git" | ".slopgate"))
                    || !a
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._/-".contains(&b))
                    || !crate::engine::is_test_path(a)
                {
                    return false;
                }
                let (Ok(test), Ok(base)) = (
                    util::resolve_inside(&cwd, a),
                    util::resolve_inside(&cwd, dir),
                ) else {
                    return false;
                };
                if !test.starts_with(base) || !test.is_file() {
                    return false;
                }
            }
        }
        true
    }
}
pub(crate) fn selector(v: &str) -> bool {
    !v.trim().is_empty()
        && v.len() <= 256
        && !v.starts_with('-')
        && !v.contains("..")
        && v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._- ()".contains(&b))
}
fn log_count() -> usize {
    256
}
fn log_days() -> u64 {
    30
}
fn original_limit() -> u64 {
    512 * 1024 * 1024
}
fn probes() -> usize {
    8
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Policy {
    #[serde(default = "log_count")]
    pub max_logs: usize,
    #[serde(default = "log_days")]
    pub max_age_days: u64,
    #[serde(default = "original_limit")]
    pub max_originals_bytes: u64,
    #[serde(default = "probes")]
    pub mutation_budget: usize,
    #[serde(default)]
    pub allow_patterns: Vec<CommandPattern>,
    #[serde(default)]
    pub native_checkers: Vec<String>,
    #[serde(default)]
    pub runner_backend: Option<String>,

    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub capabilities: Vec<crate::engine::behavior::Capability>,
    pub schema: u32,
    pub name: String,
    /// When true, unverified required checks fail closed.
    pub fail_closed_unverified: bool,
    /// Zero discovered tests may satisfy a required test run.
    pub allow_zero_tests: bool,
    #[serde(default)]
    pub required_suites: Vec<Vec<String>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub acceptance_tests: Vec<AcceptanceTest>,
    /// Additional suites selected by changed project-relative files or directory prefixes.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub component_suites: std::collections::BTreeMap<String, Vec<Vec<String>>>,
    /// Exact invocations allowed by the external operator. None inherits the binary policy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_commands: Option<Vec<Vec<String>>>,
    /// Explicit shell approval. Default false. Legacy `cmd` strings stay rejected.
    pub shell_approved: bool,
    /// Hash of the only script allowed to run under shell mode, if any.
    pub shell_script_sha256: Option<String>,
    pub adversarial: bool,
    pub max_file_bytes: u64,
    pub max_log_bytes: u64,
    pub command_timeout_ms: u64,
    pub max_parallel: usize,
    pub http_allow: Vec<String>,
    pub allow_loopback_http: bool,
    pub doc_network: bool,
    pub binaries: Vec<String>,
    pub extra_binary_paths: Vec<String>,
    /// Trusted commands for regeneration. Each entry is argv, never a shell string.
    pub regen_commands: Vec<Vec<String>>,
    pub layer_rules: Vec<LayerRule>,
    pub require_acceptance_evidence: bool,
    pub require_negative_paths_at: String,
    pub cache_hermetic_only: bool,
    pub protected_policy: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LayerRule {
    pub from_prefix: String,
    pub forbid_prefixes: Vec<String>,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            max_logs: log_count(),
            max_age_days: log_days(),
            max_originals_bytes: original_limit(),
            mutation_budget: probes(),
            allow_patterns: vec![],
            native_checkers: vec![],
            runner_backend: None,
            schema: SCHEMA,
            name: "slopgate-default".into(),
            fail_closed_unverified: true,
            allow_zero_tests: false,
            required_suites: vec![],
            acceptance_tests: vec![],
            capabilities: vec![],
            component_suites: Default::default(),
            allowed_commands: None,
            shell_approved: false,
            shell_script_sha256: None,
            adversarial: false,
            max_file_bytes: 1_000_000,
            max_log_bytes: 8 * 1024 * 1024,
            command_timeout_ms: 120_000,
            max_parallel: 4,
            http_allow: Vec::new(),
            allow_loopback_http: false,
            doc_network: false,
            binaries: default_binaries(),
            extra_binary_paths: Vec::new(),
            regen_commands: Vec::new(),
            layer_rules: vec![LayerRule {
                from_prefix: "domain/".into(),
                forbid_prefixes: vec!["http/".into(), "cli/".into(), "mcp/".into()],
            }],
            require_acceptance_evidence: true,
            require_negative_paths_at: "medium".into(),
            cache_hermetic_only: true,
            protected_policy: false,
        }
    }
}

fn default_binaries() -> Vec<String> {
    [
        "git",
        "grep",
        "cargo",
        "rustc",
        "rustfmt",
        "python",
        "python3",
        "pytest",
        "ruff",
        "node",
        "npm",
        "npx",
        "tsc",
        "go",
        "dotnet",
        "java",
        "javac",
        "mvn",
        "gradle",
        "cmake",
        "ctest",
        "gcc",
        "g++",
        "clang",
        "clang++",
        "cl",
        "ruby",
        "rspec",
        "mix",
        "prove",
        "php",
        "phpunit",
        "shellcheck",
        "bats",
        "buf",
        "sqlite3",
        "psql",
        "mysql",
        "sqlx",
        "slopgate",
    ]
    .into_iter()
    .map(str::to_string)
    .collect()
}

impl Policy {
    pub fn hash(&self) -> Result<String> {
        Ok(sha256_hex(&serde_json::to_vec(self)?))
    }

    fn validate_workspace(&self) -> Result<()> {
        let d = Self::default();
        if !self.allow_patterns.is_empty()
            || !self.native_checkers.is_empty()
            || self.runner_backend.is_some()
            || self.max_logs != d.max_logs
            || self.max_age_days != d.max_age_days
            || self.max_originals_bytes != d.max_originals_bytes
            || !self.capabilities.is_empty()
            || !self.acceptance_tests.is_empty()
            || self.binaries.iter().any(|x| !d.binaries.contains(x))
            || !self.extra_binary_paths.is_empty()
            || self.allow_zero_tests
            || self.shell_approved
            || self.doc_network
            || self.allow_loopback_http
            || !self.http_allow.is_empty()
            || !self.regen_commands.is_empty()
            || !self.require_acceptance_evidence
            || !self.fail_closed_unverified
            || self.command_timeout_ms > d.command_timeout_ms
            || self.max_log_bytes > d.max_log_bytes
            || self.max_file_bytes > d.max_file_bytes
            || self.max_parallel > d.max_parallel
        {
            return Err(SgError::fail("workspace_policy","Workspace policy cannot expand privileges or weaken required evidence. Use a trusted external policy."));
        }
        Ok(())
    }

    pub fn load(root: &Path) -> Result<(Self, PolicyOrigin)> {
        if let Some(raw) = std::env::var_os("SLOPGATE_POLICY") {
            let path = PathBuf::from(raw);
            let policy: Self = util::read_json(&path)?;
            policy.validate()?;
            let protected = !util::path_within(root, &std::fs::canonicalize(&path)?);
            if !protected {
                policy.validate_workspace()?;
            }
            return Ok((
                Policy {
                    protected_policy: protected,
                    ..policy
                },
                PolicyOrigin {
                    path: Some(path),
                    trusted_location: protected,
                    source: "env",
                },
            ));
        }
        let local = root.join(".slopgate").join("policy.json");
        if local.is_file() {
            let policy: Self =
                util::read_json(&util::resolve_inside(root, ".slopgate/policy.json")?)?;
            policy.validate_workspace()?;
            policy.validate()?;
            return Ok((
                Policy {
                    protected_policy: false,
                    ..policy
                },
                PolicyOrigin {
                    path: Some(local),
                    trusted_location: false,
                    source: "workspace",
                },
            ));
        }
        Ok((
            Self::default(),
            PolicyOrigin {
                path: None,
                trusted_location: false,
                source: "builtin",
            },
        ))
    }

    pub fn validate(&self) -> Result<()> {
        if self.mutation_budget > 64
            || self
                .runner_backend
                .as_deref()
                .is_some_and(|s| s != "bubblewrap")
            || self
                .native_checkers
                .iter()
                .any(|s| !matches!(s.as_str(), "tsc" | "mypy" | "pyright" | "go" | "cargo"))
            || self.allow_patterns.iter().any(|p| {
                p.prefix.is_empty()
                    || crate::exec::test_runner(&p.prefix).is_none()
                    || p.cwd.is_empty()
            })
        {
            return Err(SgError::fail(
                "policy",
                "Invalid command pattern, backend, native checker or mutation budget",
            ));
        }
        if self.schema == 0 || self.schema > SCHEMA {
            return Err(SgError::fail(
                "policy_schema",
                format!("unsupported policy schema {}", self.schema),
            ));
        }
        if self.max_log_bytes == 0 || self.max_file_bytes == 0 || self.command_timeout_ms == 0 {
            return Err(SgError::fail("limits", "All limits must be positive"));
        }
        if self.max_parallel == 0 || self.max_parallel > 32 {
            return Err(SgError::fail(
                "policy_parallel",
                "max_parallel must be 1..=32",
            ));
        }
        if self.shell_approved && self.shell_script_sha256.is_none() {
            return Err(SgError::fail(
                "shell_unscoped",
                "shell_approved requires shell_script_sha256 of the single approved script",
            ));
        }
        if self.component_suites.iter().any(|(path, suites)| {
            suites.is_empty()
                || path.is_empty()
                || path.contains(['\\', ':', '\0', '*', '?'])
                || path != "."
                    && path
                        .trim_end_matches('/')
                        .split('/')
                        .any(|part| matches!(part, "" | "." | ".."))
        }) {
            return Err(SgError::fail(
                "component_path",
                "Use relative slash-separated file or directory names with at least one suite.",
            ));
        }
        crate::engine::behavior::validate_policy(&self.capabilities)?;
        let mut unique = std::collections::BTreeSet::new();
        if self.acceptance_tests.len() > 16
            || self.acceptance_tests.iter().any(|test| {
                test.requirements.is_empty()
                    || test.cases.is_empty()
                    || test.files.is_empty()
                    || test
                        .requirements
                        .iter()
                        .chain(&test.cases)
                        .any(|s| s.trim().is_empty())
                    || !unique.insert(&test.argv)
                    || test.files.iter().any(|(path, digest)| {
                        path.contains(['\\', ':'])
                            || path
                                .split('/')
                                .any(|s| matches!(s, "" | "." | ".." | ".git" | ".slopgate"))
                            || digest.len() != 64
                            || !digest.bytes().all(|b| b.is_ascii_hexdigit())
                    })
                    || crate::replay::validate(&test.argv).is_err()
            })
        {
            return Err(SgError::fail("acceptance_policy","Use up to 16 distinct supported suites with requirement labels, test case IDs and SHA-256 file pins."));
        }
        let required = self
            .required_suites
            .iter()
            .chain(self.component_suites.values().flatten())
            .chain(self.acceptance_tests.iter().map(|t| &t.argv))
            .chain(self.capabilities.iter().map(|t| &t.argv));
        if required.clone().count() > 32
            || required.clone().any(|s| {
                crate::exec::test_runner(s).is_none()
                    || s.iter().any(|arg| arg.contains(['\0', '\r', '\n']))
                    || (self.allowed_commands.is_some() || !self.allow_patterns.is_empty())
                        && !self
                            .allowed_commands
                            .as_ref()
                            .is_some_and(|list| list.contains(s))
            })
        {
            return Err(SgError::fail(
                "suite_policy",
                "Use at most 32 recognized test commands permitted by allowed_commands.",
            ));
        }
        for cmd in &self.regen_commands {
            if cmd.is_empty() || cmd.iter().any(|p| p.contains('\n')) {
                return Err(SgError::fail(
                    "regen_command",
                    "regen commands must be non-empty argv",
                ));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct PolicyOrigin {
    pub path: Option<PathBuf>,
    pub trusted_location: bool,
    pub source: &'static str,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_policy_rejects_shell_and_hashes() {
        let policy = Policy::default();
        assert!(!policy.shell_approved);
        assert!(policy.hash().unwrap().len() == 64);
        assert!(policy.validate().is_ok());
    }

    #[test]
    fn shell_without_script_hash_is_rejected() {
        let policy = Policy {
            shell_approved: true,
            ..Policy::default()
        };
        assert!(policy.validate().is_err());
    }
}
