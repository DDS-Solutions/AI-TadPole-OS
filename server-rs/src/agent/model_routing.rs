//! @docs ARCHITECTURE:Registry
//!
//! ### AI Context Alignment
//! - **Subsystem**: Sovereign Engine / Agent Runner / model_routing
//!
//! ### ⚠️ Invariants & Non-Negotiables
//! - `[Structural]` Type-safe state handling and bounded execution without unhandled panics.
//!
//! ### 🔍 Debugging & Observability
//! - **Local Errors**: none
//! - **Telemetry Targets**: none declared
//! - **Witness Tests**: none declared

use crate::agent::types::{ModelConfig, ModelProvider};

pub const PRIVACY_FALLBACK_MODEL: &str = "phi3.5-safe:latest";

/// Checks whether a provider/url pair targets a local endpoint.
/// When a `ModelProvider::Ollama` entry carries an explicit remote `base_url`,
/// it is NOT treated as local so Privacy Mode and URL checks cannot be bypassed.
pub(crate) fn is_local_endpoint(provider: &ModelProvider, url_opt: Option<&str>) -> bool {
    let Some(url) = url_opt.map(str::trim).filter(|s| !s.is_empty()) else {
        return matches!(provider, ModelProvider::Ollama);
    };
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };

    let host_lower = host.to_lowercase();
    if host_lower == "localhost" || host_lower == "host.docker.internal" {
        return true;
    }

    let host_clean = host_lower
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(&host_lower);

    if let Ok(ip) = host_clean.parse::<std::net::IpAddr>() {
        return match ip {
            std::net::IpAddr::V4(ipv4) => {
                ipv4.is_loopback() || ipv4.is_private() || ipv4.is_link_local()
            }
            std::net::IpAddr::V6(ipv6) => ipv6.is_loopback(),
        };
    }

    false
}

/// Checks whether a full model config targets a local endpoint.
pub(crate) fn is_local_model_config(config: &ModelConfig) -> bool {
    is_local_endpoint(&config.provider, config.base_url.as_deref())
}

/// Deterministic local fallback used when Privacy Shield is active and no
/// configured local slot is available. Honors the Settings Default Intelligence Model
/// when supplied and local; otherwise leaves `model_id` empty so provider resolution
/// probes Ollama dynamically instead of forcing a hardcoded model.
pub(crate) fn privacy_fallback_config(
    settings_default_model: Option<&str>,
    settings_default_provider: Option<&str>,
) -> ModelConfig {
    let default_model = settings_default_model
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let default_provider = settings_default_provider
        .and_then(ModelProvider::from_str)
        .unwrap_or(ModelProvider::Ollama);
    let model_id = if default_provider == ModelProvider::Ollama {
        default_model.unwrap_or("").to_string()
    } else {
        String::new()
    };
    ModelConfig {
        provider: ModelProvider::Ollama,
        model_id,
        api_key: None,
        base_url: None,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ollama_is_local_only_without_remote_base_url() {
        assert!(is_local_endpoint(&ModelProvider::Ollama, None));
        assert!(is_local_endpoint(
            &ModelProvider::Ollama,
            Some("http://127.0.0.1:11434/v1")
        ));
        assert!(!is_local_endpoint(
            &ModelProvider::Ollama,
            Some("https://example.com")
        ));
    }

    #[test]
    fn test_openai_compatible_local_urls_are_local() {
        assert!(is_local_endpoint(
            &ModelProvider::Openai,
            Some("http://localhost:11434")
        ));
        assert!(is_local_endpoint(
            &ModelProvider::Openai,
            Some("http://host.docker.internal:11434")
        ));
        assert!(is_local_endpoint(
            &ModelProvider::Openai,
            Some("http://127.0.0.1:1234/v1")
        ));
        assert!(is_local_endpoint(
            &ModelProvider::Openai,
            Some("http://10.0.0.1:11434")
        ));
        assert!(is_local_endpoint(
            &ModelProvider::Openai,
            Some("http://10.0.0.1:11434")
        ));
        assert!(is_local_endpoint(
            &ModelProvider::Openai,
            Some("http://10.0.0.1:11434")
        ));
        assert!(is_local_endpoint(
            &ModelProvider::Openai,
            Some("http://[::1]:11434")
        ));
    }

    #[test]
    fn test_cloud_urls_and_missing_base_url_are_not_local() {
        assert!(!is_local_endpoint(
            &ModelProvider::Openai,
            Some("https://api.openai.com/v1")
        ));
        assert!(!is_local_endpoint(
            &ModelProvider::Gemini,
            Some("https://generativelanguage.googleapis.com")
        ));
        assert!(!is_local_endpoint(&ModelProvider::Openai, None));
    }

    #[test]
    fn test_privacy_fallback_config_respects_settings_default() {
        let with_local = privacy_fallback_config(Some("gemma4:12b"), Some("ollama"));
        assert_eq!(with_local.provider, ModelProvider::Ollama);
        assert_eq!(with_local.model_id, "gemma4:12b");
        assert!(with_local.api_key.is_none());
        assert!(with_local.base_url.is_none());

        let with_cloud = privacy_fallback_config(Some("gpt-4o"), Some("openai"));
        assert_eq!(with_cloud.provider, ModelProvider::Ollama);
        assert_eq!(with_cloud.model_id, "");
    }
}
