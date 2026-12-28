use std::fmt;

/// Process exit contract: 0 pass, 1 fail, 2 unverified, 3 internal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExitClass {
    Pass = 0,
    Fail = 1,
    Unverified = 2,
    Internal = 3,
}

impl ExitClass {
    pub fn as_code(self) -> i32 {
        self as i32
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pass => "PASS",
            Self::Fail => "FAIL",
            Self::Unverified => "UNVERIFIED",
            Self::Internal => "INTERNAL",
        }
    }
}

#[derive(Debug, Clone)]
pub struct SgError {
    pub class: ExitClass,
    pub code: &'static str,
    pub message: String,
}

impl SgError {
    pub fn response(&self) -> serde_json::Value {
        let next = match self.code {
            "user_edit" => "Review the external change with its author before starting a new edit.",
            "invalid_response" => "Return one complete definition per unique symbol, with no prose. Do not repeat the rejected bundle.",
            "parse_budget" => "Retry once on a smaller file or when the system is less busy.",
            "command_denied" | "shell_disabled" => {
                "Check the allowed argv in project policy. Do not retry a denied invocation."
            }
            "hash_conflict" | "stale_cursor" | "no_match" | "ambiguous_match" => {
                "Refresh the target and use its current hash with unique context."
            }
            "target" | "protected_path" | "path" | "path_escape" => {
                "Choose a regular project file outside internal directories."
            }
            "acceptance_coverage" => "Start with all requirement labels from the external policy.",
            "acceptance_drift" | "acceptance_policy" => {
                "Check the operator policy, trusted test files and expected case IDs."
            }
            "policy_changed" => {
                "Reopen the server and start a fresh task under the current policy."
            }
            "tree_changed" => {
                "Refresh the project snapshot after edits stop and repeat verification."
            }
            "challenge_scope" => {
                "Choose one supported integer function and an approved test command."
            }
            "lifecycle" | "profile" | "unsupported" => {
                "Check supported languages and frameworks in the probe schema."
            }
            "lock" | "dependencies" => {
                "Select one supported manifest and validate its lockfile format."
            }
            "args" | "unknown_argument" | "invalid_args" => {
                "Check the tool schema and correct the arguments."
            }
            "syntax" | "encoding" => "Check the input syntax and UTF-8 encoding.",
            _ => match self.class {
                ExitClass::Internal => {
                    "Check the server log and project permissions before retrying."
                }
                ExitClass::Unverified => "Resolve the missing evidence before verification.",
                _ => "Correct the reported input or project state before retrying.",
            },
        };

        // Phase 1: Enhanced error response with structured guidance
        let mut response = serde_json::json!({
            "code": self.code,
            "message": crate::util::redact(&self.message),
            "status": self.class.as_str(),
            "next": next
        });

        // Add error category for better client handling
        let category = match self.code {
            "invalid_response" => "validation",
            "user_edit" => "external_change",
            "parse_budget" => "resource_limit",
            "hash_conflict" | "stale_cursor" | "no_match" | "ambiguous_match" => "edit_conflict",
            "command_denied" | "shell_disabled" => "permission",
            "target" | "protected_path" | "path" | "path_escape" => "path_error",
            "acceptance_coverage" | "acceptance_drift" | "acceptance_policy" => "acceptance",
            "policy_changed" | "tree_changed" => "state_change",
            "lifecycle" | "profile" | "unsupported" => "capability",
            "lock" | "dependencies" => "dependency",
            "args" | "unknown_argument" | "invalid_args" => "validation",
            "syntax" | "encoding" => "format",
            _ => match self.class {
                ExitClass::Internal => "internal",
                ExitClass::Unverified => "evidence",
                _ => "general",
            },
        };

        response["category"] = serde_json::json!(category);
        response["retryable"] = serde_json::json!(matches!(
            category,
            "edit_conflict" | "state_change" | "validation" | "resource_limit"
        ));

        response
    }
    pub fn fail(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            class: ExitClass::Fail,
            code,
            message: message.into(),
        }
    }

    pub fn unverified(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            class: ExitClass::Unverified,
            code,
            message: message.into(),
        }
    }

    pub fn internal(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            class: ExitClass::Internal,
            code,
            message: message.into(),
        }
    }
}

impl fmt::Display for SgError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for SgError {}

impl From<std::io::Error> for SgError {
    fn from(value: std::io::Error) -> Self {
        Self::internal("io", value.to_string())
    }
}

impl From<serde_json::Error> for SgError {
    fn from(value: serde_json::Error) -> Self {
        Self::internal("json", value.to_string())
    }
}

pub type Result<T> = std::result::Result<T, SgError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_error_response_includes_category_and_retryable() {
        let err = SgError::fail("hash_conflict", "test message");
        let response = err.response();

        assert_eq!(response["code"], "hash_conflict");
        assert_eq!(response["category"], "edit_conflict");
        assert_eq!(response["retryable"], true);
        assert_eq!(response["status"], "FAIL");
    }

    #[test]
    fn test_error_response_permission_category() {
        let err = SgError::fail("command_denied", "test message");
        let response = err.response();

        assert_eq!(response["code"], "command_denied");
        assert_eq!(response["category"], "permission");
        assert_eq!(response["retryable"], false);
    }

    #[test]
    fn test_error_response_validation_category() {
        let err = SgError::fail("invalid_args", "test message");
        let response = err.response();

        assert_eq!(response["code"], "invalid_args");
        assert_eq!(response["category"], "validation");
        assert_eq!(response["retryable"], true);
    }

    #[test]
    fn test_error_response_internal_category() {
        let err = SgError::internal("io", "test message");
        let response = err.response();

        assert_eq!(response["code"], "io");
        assert_eq!(response["category"], "internal");
        assert_eq!(response["retryable"], false);
    }

    #[test]
    fn test_error_response_unverified_category() {
        let err = SgError::unverified("evidence", "test message");
        let response = err.response();

        assert_eq!(response["code"], "evidence");
        assert_eq!(response["category"], "evidence");
        assert_eq!(response["retryable"], false);
    }
}
