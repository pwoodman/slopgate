use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Risk {
    Tiny,
    Small,
    Medium,
    Large,
    Critical,
}

impl Risk {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Tiny => "tiny",
            Self::Small => "small",
            Self::Medium => "medium",
            Self::Large => "large",
            Self::Critical => "critical",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "tiny" => Some(Self::Tiny),
            "small" => Some(Self::Small),
            "medium" => Some(Self::Medium),
            "large" => Some(Self::Large),
            "critical" => Some(Self::Critical),
            _ => None,
        }
    }

    pub fn at_least(self, floor: Self) -> bool {
        self.rank() >= floor.rank()
    }

    fn rank(self) -> u8 {
        match self {
            Self::Tiny => 0,
            Self::Small => 1,
            Self::Medium => 2,
            Self::Large => 3,
            Self::Critical => 4,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct RiskReport {
    pub level: Risk,
    pub reasons: Vec<String>,
    pub flows: Vec<String>,
}

/// Risk follows affected behavior. Line count is intentionally not an input.
pub fn classify(paths: &[String], symbols: &[String]) -> RiskReport {
    let mut level = Risk::Tiny;
    let mut reasons = Vec::new();
    let mut flows = Vec::new();
    let blob = paths
        .iter()
        .chain(symbols.iter())
        .cloned()
        .collect::<Vec<_>>()
        .join("\n")
        .to_ascii_lowercase();
    let bump = |level: &mut Risk, next: Risk, reasons: &mut Vec<String>, why: &str| {
        if next.rank() > level.rank() {
            *level = next;
        }
        reasons.push(why.to_string());
    };
    if blob.is_empty() {
        reasons.push("no affected paths".into());
        return RiskReport {
            level,
            reasons,
            flows,
        };
    }
    if paths.iter().all(|p| is_doc(p)) {
        bump(
            &mut level,
            Risk::Tiny,
            &mut reasons,
            "documentation-only paths",
        );
        flows.push("docs".into());
        return RiskReport {
            level,
            reasons,
            flows,
        };
    }
    bump(
        &mut level,
        Risk::Small,
        &mut reasons,
        "behavior-bearing path",
    );
    if paths.len() > 1 {
        bump(
            &mut level,
            Risk::Medium,
            &mut reasons,
            "more than one behavior-bearing path",
        );
    }
    for (needle, flow, risk) in CRITICAL {
        if blob.contains(needle) {
            flows.push((*flow).to_string());
            bump(
                &mut level,
                *risk,
                &mut reasons,
                &format!("{flow} surface `{needle}`"),
            );
        }
    }
    if paths
        .iter()
        .any(|p| p.contains("migrations/") || p.ends_with(".sql"))
        && paths
            .iter()
            .any(|p| p.contains("api/") || p.contains("http"))
    {
        bump(
            &mut level,
            Risk::Large,
            &mut reasons,
            "schema and service boundary both change",
        );
        flows.push("cross-service".into());
    }
    RiskReport {
        level,
        reasons,
        flows,
    }
}

fn is_doc(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".md") || lower.ends_with(".txt") || lower.contains("/docs/")
}

const CRITICAL: &[(&str, &str, Risk)] = &[
    ("auth", "security", Risk::Critical),
    ("login", "security", Risk::Critical),
    ("session", "security", Risk::Critical),
    ("secret", "security", Risk::Critical),
    ("crypto", "security", Risk::Critical),
    ("password", "security", Risk::Critical),
    ("tenant", "data", Risk::Critical),
    ("migration", "data", Risk::Critical),
    ("payment", "data", Risk::Critical),
    ("billing", "data", Risk::Critical),
    ("schema", "api", Risk::Large),
    ("openapi", "api", Risk::Large),
    ("proto", "api", Risk::Large),
    ("graphql", "api", Risk::Large),
    ("docker", "deployment", Risk::Large),
    ("ci.yml", "deployment", Risk::Medium),
    ("component", "ui", Risk::Medium),
    ("page", "ui", Risk::Medium),
    ("css", "ux", Risk::Small),
    ("bench", "performance", Risk::Medium),
    ("retry", "reliability", Risk::Medium),
    ("timeout", "reliability", Risk::Medium),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_is_critical_and_docs_are_tiny_regardless_of_size() {
        let docs = classify(&["docs/readme.md".into()], &[]);
        assert_eq!(docs.level, Risk::Tiny);
        let auth = classify(&["src/auth/session.rs".into()], &[]);
        assert_eq!(auth.level, Risk::Critical);
        assert!(auth.flows.iter().any(|f| f == "security"));
    }
}
