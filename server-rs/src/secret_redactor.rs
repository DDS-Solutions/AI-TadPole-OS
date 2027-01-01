//! @docs ARCHITECTURE:SecretRedaction
//!
//! ### AI Context Alignment
//! - **Subsystem**: Sovereign Engine / secret_redactor
//!
//! ### ⚠️ Invariants & Non-Negotiables
//! - `[Structural]` Type-safe state handling and bounded execution without unhandled panics.
//!
//! ### 🔍 Debugging & Observability
//! - **Local Errors**: none
//! - **Telemetry Targets**: none declared

use once_cell::sync::Lazy;
use regex::{Regex, RegexSet};
use std::sync::Arc;

/// Minimum length for a secret to be registered. Very short strings
/// (like "sk") would cause excessive false-positive redactions.
const MIN_SECRET_LEN: usize = 8;

/// Static patterns for common secret formats (Neural Shield).
static PATTERNS: Lazy<(RegexSet, Vec<Regex>)> = Lazy::new(|| {
    let patterns = vec![
        // 1. Bearer tokens in headers or strings
        r"(?i)bearer\s+[a-zA-Z0-9\-\._~+/]+=*",
        // 2. Authorization headers
        r"(?i)authorization:\s*[^\s,]+",
        // 3. JSON/Config keys: "apiKey": "...", api_key=..., apiKey: ..., etc.
        r#"(?i)("?(?:api_key|secret|password|token|key|credential)"?\s*[:=]\s*)(["']?)(?:\\.|[^"'\s\n])*(["']?)"#,
        // 4. OpenAI (legacy sk-, project sk-proj-, service-account sk-svcacct-, admin sk-admin-)
        r"(?i)sk-(?:proj-|svcacct-|admin-)?[a-zA-Z0-9_-]{20,}",
        // 5. Google Gemini
        r"(?i)AIza[0-9A-Za-z-_]{30,}",
        // 6. GitHub (classic ghp_/gho_/ghu_/ghs_/ghr_ and fine-grained github_pat_)
        r"(?i)(?:gh[pousr]_[a-zA-Z0-9]{30,}|github_pat_[a-zA-Z0-9_]{22,})",
        // 7. Anthropic
        r"(?i)sk-ant-api03-[a-zA-Z0-9\-_]{32,}",
        // 8. Groq
        r"(?i)gsk_[a-zA-Z0-9]{50,}",
        // 9. AWS Keys
        r"(?i)AKIA[0-9A-Z]{16}",
        // 10. Database URLs (PII in connection strings)
        r"(?i)(?:postgres|postgresql|mongodb|mysql|redis)://[a-zA-Z0-9\-_]+:[a-zA-Z0-9\-_]+@[a-zA-Z0-9\-_.]+",
    ];
    let set = RegexSet::new(&patterns).expect("Tadpole OS Security Heartbeat: Failed to initialize Neural Shield RegexSet. Check static patterns in secret_redactor.rs");
    let regexes = patterns
        .iter()
        .map(|p| Regex::new(p).expect("Tadpole OS Security Heartbeat: Failed to initialize Neural Shield Regex. Check patterns in secret_redactor.rs"))
        .collect();
    (set, regexes)
});

/// Thread-safe secret redactor that holds known sensitive values.
#[derive(Debug, Clone)]
pub struct SecretRedactor {
    /// The actual secret values to scan for (never logged).
    secrets: Arc<Vec<String>>,
}

impl SecretRedactor {
    /// Build a redactor from the current environment.
    /// Only registers non-empty values from known sensitive env vars.
    pub fn from_env() -> Self {
        let sensitive_vars = [
            "NEURAL_TOKEN",
            "GOOGLE_API_KEY",
            "GROQ_API_KEY",
            "OPENAI_API_KEY",
            "ANTHROPIC_API_KEY",
            "INCEPTION_API_KEY",
            "DEEPSEEK_API_KEY",
            "DISCORD_WEBHOOK",
        ];

        let secrets: Vec<String> = sensitive_vars
            .iter()
            .filter_map(|var| std::env::var(var).ok())
            .filter(|val| val.len() >= MIN_SECRET_LEN)
            .collect();

        tracing::info!(
            "🔐 [SecretRedactor] Initialized with {} registered secret(s) and Neural Shield patterns.",
            secrets.len()
        );

        Self {
            secrets: Arc::new(secrets),
        }
    }

    /// Returns a new copy of the input where any known secret is replaced
    /// with `[REDACTED]`. Performs a simple substring scan AND pattern matching.
    pub fn scrub(&self, text: &str) -> String {
        let mut result = text.to_string();

        // 1. Scrub registered environment secrets
        for secret in self.secrets.iter() {
            if result.contains(secret.as_str()) {
                result = result.replace(secret.as_str(), "[REDACTED]");
            }
        }

        // 2. Scrub via Neural Shield (Regex) — single-pass evaluation
        let (set, regexes) = &*PATTERNS;
        let matches = set.matches(&result);
        if matches.matched_any() {
            for (idx, re) in regexes.iter().enumerate() {
                if matches.matched(idx) {
                    // Special handling for JSON keys to preserve the key but redact the value
                    if idx == 2 {
                        result = re.replace_all(&result, r#"$1$2[REDACTED]$3"#).to_string();
                    } else {
                        result = re.replace_all(&result, "[REDACTED]").to_string();
                    }
                }
            }
        }

        result
    }

    /// Backwards compatibility for the old name.
    pub fn redact(&self, text: &str) -> String {
        self.scrub(text)
    }

    /// Returns true if the redactor has any secrets or patterns.
    #[allow(dead_code)]
    pub fn is_active(&self) -> bool {
        !self.secrets.is_empty()
    }

    /// Checks if a string contains any of the registered environment secrets.
    pub fn contains_registered_secret(&self, text: &str) -> bool {
        for secret in self.secrets.iter() {
            if !secret.is_empty() && text.contains(secret.as_str()) {
                return true;
            }
        }
        false
    }

    /// Creates a redactor initialized with explicit secret values.
    #[cfg(test)]
    pub fn with_secrets(secrets: Vec<String>) -> Self {
        Self {
            secrets: Arc::new(secrets),
        }
    }

    /// Creates a no-op redactor for testing.
    #[cfg(test)]
    pub fn noop() -> Self {
        Self {
            secrets: Arc::new(Vec::new()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_redact_known_secret() {
        let redactor = SecretRedactor {
            secrets: Arc::new(vec!["sk-abcdef123456789".to_string()]),
        };
        let input = "Error: Invalid API Key: sk-abcdef123456789";
        let output = redactor.redact(input);
        assert_eq!(output, "Error: Invalid API Key: [REDACTED]");
        assert!(!output.contains("sk-abcdef"));
    }

    #[test]
    fn test_no_false_positive() {
        let redactor = SecretRedactor {
            secrets: Arc::new(vec!["my-secret-key-12345".to_string()]),
        };
        let input = "Normal log message with no secrets";
        assert_eq!(redactor.redact(input), input);
    }

    #[test]
    fn test_multiple_secrets() {
        let redactor = SecretRedactor {
            secrets: Arc::new(vec![
                "secret-one-12345678".to_string(),
                "secret-two-87654321".to_string(),
            ]),
        };
        let input = "Key1: secret-one-12345678, Key2: secret-two-87654321";
        let output = redactor.redact(input);
        assert_eq!(output, "Key1: [REDACTED], Key2: [REDACTED]");
    }

    #[test]
    fn test_noop_redactor() {
        let redactor = SecretRedactor::noop();
        assert!(!redactor.is_active());
        let input = "anything goes";
        assert_eq!(redactor.redact(input), input);
    }

    #[test]
    fn test_redact_unquoted_secret() {
        let redactor = SecretRedactor::noop();
        let input = "api_key=some-unquoted-secret-value";
        let output = redactor.redact(input);
        assert_eq!(output, "api_key=[REDACTED]");

        let input_col = "api_key: some-other-secret";
        let output_col = redactor.redact(input_col);
        assert_eq!(output_col, "api_key: [REDACTED]");
    }

    #[test]
    fn test_redact_modern_provider_tokens() {
        let redactor = SecretRedactor::noop();
        let samples = [
            "openai sk-proj-AbCdEf1234567890_xyz-9876543210",
            "svc sk-svcacct-AbCdEf1234567890_xyz-9876543210",
            "gh github_pat_11ABCDEFG0123456789_xyz9876543210",
            "gho gho_AbCdEf1234567890AbCdEf12345678901234",
            "ant sk-ant-api03-AbCdEf1234567890_xyz-9876543210123456",
        ];
        for sample in samples {
            let scrubbed = redactor.scrub(sample);
            assert!(
                scrubbed.contains("[REDACTED]"),
                "Expected redaction for sample: {sample}, got: {scrubbed}"
            );
            assert!(
                !scrubbed.contains("AbCdEf1234567890") && !scrubbed.contains("11ABCDEFG"),
                "Secret leaked in scrubbed output: {scrubbed}"
            );
        }
    }
}
