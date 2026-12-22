//! @docs ARCHITECTURE:Security:RemoteProtocol
//!
//! ### AI Context Alignment
//! - **Subsystem**: Sovereign Engine / Security / RemoteProtocol
//! - **Primary Entrypoints**: `verify_paired_request`, `verify_remote_decision_signature`, `validate_public_key_format`
//!
//! ### ⚠️ Invariants & Non-Negotiables
//! - `[Structural]` Ed25519 signature validation with timestamp freshness and nonce single-use anti-replay checks.
//! - `[Structural]` Prevents paired device key substitution without explicit prior revocation.
//!
//! ### 🔍 Debugging & Observability
//! - **Local Errors**: `AppError`
//! - **Telemetry Targets**: none declared
//! - **Witness Tests**: none declared

use crate::error::AppError;
use base64::Engine;
use dashmap::{mapref::entry::Entry, DashMap};
use ed25519_dalek::{Verifier, VerifyingKey};
use once_cell::sync::Lazy;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::time::{SystemTime, UNIX_EPOCH};

pub const MAX_PAIRING_TOKENS: usize = 64;
pub const MAX_NONCES_PER_DEVICE: usize = 500;

/// Serializes paired-device mutations across SQLite and the in-memory registry (MED-1).
pub static PAIRED_DEVICE_WRITE_LOCK: Lazy<tokio::sync::Mutex<()>> =
    Lazy::new(|| tokio::sync::Mutex::new(()));

/// Serializes remote bridge configuration toggle + persistence (MED-4).
pub static REMOTE_CONFIG_WRITE_LOCK: Lazy<tokio::sync::Mutex<()>> =
    Lazy::new(|| tokio::sync::Mutex::new(()));

#[derive(Debug, Clone)]
pub struct PairingChallengeToken {
    pub _created_at: u64,
    pub expires_at: u64,
}

/// Ephemeral pairing challenge tokens generated for Desktop QR code scanning (3-minute TTL).
pub static PAIRING_TOKENS: Lazy<DashMap<String, PairingChallengeToken>> = Lazy::new(DashMap::new);

/// Registered paired companion devices (starts clean with no hardcoded fallback).
pub static PAIRED_DEVICES: Lazy<DashMap<String, PairedDevice>> = Lazy::new(DashMap::new);

/// Recently accepted per-device nonces. Entries are retained for the same window
/// as request timestamps so a captured signed request cannot be replayed.
pub static USED_REQUEST_NONCES: Lazy<DashMap<String, u64>> = Lazy::new(DashMap::new);

pub static NONCE_PERSISTENCE_POOL: parking_lot::RwLock<Option<sqlx::SqlitePool>> =
    parking_lot::RwLock::new(None);

pub const REMOTE_REQUEST_MAX_SKEW_SECS: u64 = 300;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairedDevice {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub user_name: String,
    pub public_key: String,
    /// Optional separate hardware-biometric-only Ed25519 key for HITL decision signing (RMS-03).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision_public_key: Option<String>,
    pub paired_at: String,
    pub status: String,
}

impl PairedDevice {
    /// Returns the authoritative Ed25519 key required for HITL oversight decision proofs.
    /// When a companion registers a dedicated biometric-only decision key, the background
    /// session key cannot sign oversight approvals.
    pub fn effective_decision_key(&self) -> &str {
        self.decision_public_key
            .as_deref()
            .filter(|k| !k.trim().is_empty())
            .unwrap_or(&self.public_key)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingOversightItem {
    pub id: String,
    pub agent_name: String,
    pub tool_name: String,
    pub target_resource: String,
    pub rationale: String,
    pub timestamp: String,
    #[serde(default)]
    pub action_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairingTokenResponse {
    pub token: String,
    pub expires_in_seconds: u64,
    pub node_ip: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteBridgeConfigResponse {
    pub enabled: bool,
    pub lan_ip: String,
    pub tailscale_ip: String,
    pub server_port: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteBridgeConfigUpdate {
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairRequestPayload {
    pub token: String,
    pub device_id: String,
    pub device_name: String,
    #[serde(default)]
    pub user_name: String,
    pub public_key: String,
    #[serde(default)]
    pub decision_public_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceUpdatePayload {
    pub device_name: String,
    #[serde(default)]
    pub user_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteDecisionPayload {
    pub approval_id: String,
    pub decision: String, // "approved" | "rejected"
    pub decided_by: String,
    pub signature: Option<String>,
    pub timestamp: u64,
    pub nonce: String,
    #[serde(default)]
    pub action_hash: Option<String>,
    #[serde(default)]
    pub reason: Option<String>,
}

/// Computes the canonical SHA-256 hex digest binding a pending oversight action's
/// tool name, target resource, and rationale so signed approvals cannot be re-targeted.
pub fn compute_action_hash(tool_name: &str, target_resource: &str, rationale: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(tool_name.as_bytes());
    hasher.update(b"|");
    hasher.update(target_resource.as_bytes());
    hasher.update(b"|");
    hasher.update(rationale.as_bytes());
    hex::encode(hasher.finalize())
}

/// Computes the canonical SHA-256 hex digest for an optional rejection/approval reason note.
pub fn compute_reason_hash(reason: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(reason.trim().as_bytes());
    hex::encode(hasher.finalize())
}

pub fn unix_timestamp_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub fn decode_signature(signature: &str) -> Result<ed25519_dalek::Signature, AppError> {
    let sig_bytes = hex::decode(signature)
        .or_else(|_| base64::engine::general_purpose::STANDARD.decode(signature))
        .map_err(|_| AppError::BadRequest("Signature must be hex or base64 encoded".to_string()))?;

    if sig_bytes.len() != 64 {
        return Err(AppError::BadRequest(format!(
            "Ed25519 signature must be 64 bytes (got {})",
            sig_bytes.len()
        )));
    }

    let mut sig_array = [0u8; 64];
    sig_array.copy_from_slice(&sig_bytes);
    Ok(ed25519_dalek::Signature::from_bytes(&sig_array))
}

pub fn validate_request_freshness(timestamp: u64, nonce: &str) -> Result<(), AppError> {
    if nonce.trim().len() < 16 || nonce.len() > 128 {
        return Err(AppError::BadRequest(
            "Remote request nonce must contain 16-128 characters".to_string(),
        ));
    }

    let now = unix_timestamp_secs();
    if now.abs_diff(timestamp) > REMOTE_REQUEST_MAX_SKEW_SECS {
        return Err(AppError::Unauthorized(
            "Remote request timestamp is outside the accepted five-minute window".to_string(),
        ));
    }
    Ok(())
}

pub async fn consume_request_nonce(
    device_id: &str,
    nonce: &str,
    timestamp: u64,
) -> Result<(), AppError> {
    const MAX_TRACKED_NONCES: usize = 10_000;
    let cutoff = unix_timestamp_secs().saturating_sub(REMOTE_REQUEST_MAX_SKEW_SECS);
    USED_REQUEST_NONCES.retain(|_, accepted_at| *accepted_at >= cutoff);
    let device_prefix = format!("{device_id}:");
    let device_nonce_count = USED_REQUEST_NONCES
        .iter()
        .filter(|entry| entry.key().starts_with(&device_prefix))
        .count();
    if device_nonce_count >= MAX_NONCES_PER_DEVICE {
        return Err(AppError::RateLimit(
            "Per-device remote nonce rate limit reached; retry shortly".to_string(),
        ));
    }
    if USED_REQUEST_NONCES.len() >= MAX_TRACKED_NONCES {
        return Err(AppError::RateLimit(
            "Remote nonce replay cache capacity reached; retry shortly".to_string(),
        ));
    }

    let nonce_key = format!("{}:{}", device_id, nonce);
    if USED_REQUEST_NONCES.contains_key(&nonce_key) {
        return Err(AppError::Unauthorized(
            "Remote request nonce has already been used".to_string(),
        ));
    }

    let pool_opt = {
        let guard = NONCE_PERSISTENCE_POOL.read();
        guard.clone()
    };
    if let Some(pool) = pool_opt {
        if !pool.is_closed() {
            sqlx::query("DELETE FROM remote_used_nonces WHERE timestamp < ?")
                .bind(cutoff as i64)
                .execute(&pool)
                .await
                .map_err(|e| {
                    tracing::error!("❌ [Remote Nonce] Failed to prune expired nonces: {}", e);
                    AppError::InternalServerError(
                        "Failed to maintain remote nonce records".to_string(),
                    )
                })?;

            let result = sqlx::query(
                "INSERT OR IGNORE INTO remote_used_nonces (device_id, nonce, timestamp) VALUES (?, ?, ?)",
            )
                .bind(device_id)
                .bind(nonce)
                .bind(timestamp as i64)
                .execute(&pool)
                .await
                .map_err(|e| {
                    tracing::error!("❌ [Remote Nonce] Failed to persist nonce to database: {}", e);
                    AppError::InternalServerError("Failed to durably record request nonce".to_string())
                })?;
            if result.rows_affected() == 0 {
                return Err(AppError::Unauthorized(
                    "Remote request nonce has already been used".to_string(),
                ));
            }
        }
    }

    match USED_REQUEST_NONCES.entry(nonce_key) {
        Entry::Vacant(entry) => {
            entry.insert(timestamp);
            Ok(())
        }
        Entry::Occupied(_) => Err(AppError::Unauthorized(
            "Remote request nonce has already been used".to_string(),
        )),
    }
}

/// Verifies proof-of-possession headers for remote endpoints without request bodies.
/// Canonical format: `METHOD:/v1/path:timestamp:nonce`.
pub async fn verify_paired_request(
    device_id: &str,
    method: &str,
    path: &str,
    timestamp: u64,
    nonce: &str,
    signature: &str,
) -> Result<(), AppError> {
    validate_request_freshness(timestamp, nonce)?;
    let decoded_sig = decode_signature(signature)?;
    let paired_device = PAIRED_DEVICES
        .get(device_id)
        .ok_or_else(|| AppError::Unauthorized("Remote device authentication failed".to_string()))?;
    let verifying_key = validate_public_key_format(&paired_device.public_key)?;

    let method_upper = method.to_uppercase();
    let canonical_raw = format!("{}:{}:{}:{}", method_upper, path, timestamp, nonce);

    // Form alternative canonical path to handle router nesting:
    // Android signs "/v1/remote/..." while Axum nesting can strip "/v1" to "/remote/..."
    let alt_path = if let Some(stripped) = path.strip_prefix("/v1") {
        stripped.to_string()
    } else {
        format!("/v1{}", if path.starts_with('/') { path } else { "" })
    };
    let canonical_alt = format!("{}:{}:{}:{}", method_upper, alt_path, timestamp, nonce);

    let verify_res = verifying_key
        .verify(canonical_raw.as_bytes(), &decoded_sig)
        .or_else(|_| verifying_key.verify(canonical_alt.as_bytes(), &decoded_sig));

    if verify_res.is_err() {
        return Err(AppError::Unauthorized(
            "Remote device authentication failed".to_string(),
        ));
    }

    drop(paired_device);
    consume_request_nonce(device_id, nonce, timestamp).await
}

pub async fn verify_remote_decision_signature(
    device_id: &str,
    payload: &RemoteDecisionPayload,
) -> Result<Option<String>, AppError> {
    if device_id != payload.decided_by {
        return Err(AppError::Unauthorized(
            "Decision signer does not match X-Device-Id".to_string(),
        ));
    }
    validate_request_freshness(payload.timestamp, &payload.nonce)?;

    let paired_device = PAIRED_DEVICES.get(device_id).ok_or_else(|| {
        AppError::Unauthorized(
            "Decision rejected: device is not paired or has been revoked".to_string(),
        )
    })?;
    if payload.decision != "approved" && payload.decision != "rejected" {
        return Err(AppError::BadRequest(
            "Decision must be exact lowercase 'approved' or 'rejected'".to_string(),
        ));
    }
    let has_biometric_key = paired_device
        .decision_public_key
        .as_deref()
        .map(|k| !k.trim().is_empty())
        .unwrap_or(false);
    let action_hash = payload
        .action_hash
        .as_deref()
        .map(str::trim)
        .filter(|h| !h.is_empty());
    if has_biometric_key && action_hash.is_none() {
        return Err(AppError::BadRequest(
            "action_hash is required for hardware-biometric paired devices".to_string(),
        ));
    }
    let clean_reason = payload
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty());

    let verifying_key = validate_public_key_format(paired_device.effective_decision_key())?;
    let signature = payload.signature.as_deref().ok_or_else(|| {
        AppError::BadRequest("Signature is required for paired devices".to_string())
    })?;
    let canonical = match (action_hash, clean_reason) {
        (Some(hash), Some(reason)) => format!(
            "{}:{}:{}:{}:{}:{}",
            payload.approval_id,
            payload.decision,
            payload.timestamp,
            payload.nonce,
            hash,
            compute_reason_hash(reason)
        ),
        (Some(hash), None) => format!(
            "{}:{}:{}:{}:{}",
            payload.approval_id, payload.decision, payload.timestamp, payload.nonce, hash
        ),
        (None, Some(reason)) => format!(
            "{}:{}:{}:{}::{}",
            payload.approval_id,
            payload.decision,
            payload.timestamp,
            payload.nonce,
            compute_reason_hash(reason)
        ),
        (None, None) => format!(
            "{}:{}:{}:{}",
            payload.approval_id, payload.decision, payload.timestamp, payload.nonce
        ),
    };
    verifying_key
        .verify(canonical.as_bytes(), &decode_signature(signature)?)
        .map_err(|_| {
            AppError::Unauthorized("Ed25519 decision signature verification failed".to_string())
        })?;
    let verifying_key_hex = hex::encode(verifying_key.to_bytes());
    drop(paired_device);
    consume_request_nonce(device_id, &payload.nonce, payload.timestamp).await?;
    Ok(Some(verifying_key_hex))
}

/// Sweeps expired pairing tokens from the global DashMap store.
pub fn cleanup_expired_tokens() {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    PAIRING_TOKENS.retain(|_, token| token.expires_at > now);
}

/// Validates and parses a companion device public key into an Ed25519 VerifyingKey.
pub fn validate_public_key_format(key: &str) -> Result<VerifyingKey, AppError> {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return Err(AppError::BadRequest(
            "Public key cannot be empty".to_string(),
        ));
    }
    let raw_key = trimmed.strip_prefix("ed25519:").unwrap_or(trimmed);
    let key_bytes = hex::decode(raw_key)
        .or_else(|_| base64::engine::general_purpose::STANDARD.decode(raw_key))
        .map_err(|_| {
            AppError::BadRequest("Public key must be valid hex or base64 encoded bytes".to_string())
        })?;

    if key_bytes.len() != 32 {
        return Err(AppError::BadRequest(format!(
            "Ed25519 public key must be exactly 32 bytes (got {})",
            key_bytes.len()
        )));
    }

    let mut bytes = [0u8; 32];
    bytes.copy_from_slice(&key_bytes);
    VerifyingKey::from_bytes(&bytes)
        .map_err(|e| AppError::BadRequest(format!("Invalid Ed25519 public key point: {}", e)))
}

#[cfg(test)]
pub fn is_device_paired(device_id: &str) -> bool {
    PAIRED_DEVICES.contains_key(device_id)
}

#[cfg(test)]
pub fn register_paired_device_for_test(device: PairedDevice) {
    PAIRED_DEVICES.insert(device.id.clone(), device);
}

/// Initializes database persistence for remote nonces and hydrates recently consumed nonces.
pub async fn init_nonce_persistence(pool: &sqlx::SqlitePool) -> Result<(), AppError> {
    *NONCE_PERSISTENCE_POOL.write() = Some(pool.clone());
    load_recent_nonces(pool).await
}

/// Hydrates active nonces from the database into the in-memory cache on startup.
/// Prunes expired nonces older than the 5-minute skew window.
pub async fn load_recent_nonces(pool: &sqlx::SqlitePool) -> Result<(), AppError> {
    let cutoff = unix_timestamp_secs().saturating_sub(REMOTE_REQUEST_MAX_SKEW_SECS) as i64;

    // 1. Prune expired nonces from DB
    let _ = sqlx::query("DELETE FROM remote_used_nonces WHERE timestamp < ?")
        .bind(cutoff)
        .execute(pool)
        .await;

    // 2. Load active nonces into USED_REQUEST_NONCES
    let rows = sqlx::query(
        "SELECT device_id, nonce, timestamp FROM remote_used_nonces WHERE timestamp >= ?",
    )
    .bind(cutoff)
    .fetch_all(pool)
    .await
    .map_err(|e| AppError::InternalServerError(format!("Failed to hydrate nonces: {}", e)))?;

    for row in rows {
        use sqlx::Row;
        let device_id: String = row.get("device_id");
        let nonce: String = row.get("nonce");
        let nonce_key = format!("{}:{}", device_id, nonce);
        let ts: i64 = row.get("timestamp");
        USED_REQUEST_NONCES.insert(nonce_key, ts as u64);
    }

    tracing::info!(
        "🔒 [Remote Protocol] Hydrated {} active request nonce(s) from SQLite",
        USED_REQUEST_NONCES.len()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_nonce_hydration_blocks_replay_after_restart() {
        let pool = sqlx::SqlitePool::connect("sqlite::memory:").await.unwrap();
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS remote_used_nonces (
                device_id TEXT NOT NULL,
                nonce TEXT NOT NULL,
                timestamp BIGINT NOT NULL,
                created_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
                PRIMARY KEY (device_id, nonce)
            );",
        )
        .execute(&pool)
        .await
        .unwrap();

        let device_id = "test-device-replay";
        let nonce = "unique-test-nonce-12345";
        let now = unix_timestamp_secs();

        // 1. Simulate consumed nonce prior to restart
        let nonce_key = format!("{}:{}", device_id, nonce);
        sqlx::query(
            "INSERT INTO remote_used_nonces (device_id, nonce, timestamp) VALUES (?, ?, ?)",
        )
        .bind(device_id)
        .bind(nonce)
        .bind(now as i64)
        .execute(&pool)
        .await
        .unwrap();

        // 2. Simulate process restart by clearing in-memory USED_REQUEST_NONCES
        USED_REQUEST_NONCES.clear();
        assert!(!USED_REQUEST_NONCES.contains_key(&nonce_key));

        // 3. Hydrate nonces from database (as performed on startup)
        load_recent_nonces(&pool).await.unwrap();
        assert!(USED_REQUEST_NONCES.contains_key(&nonce_key));

        // 4. Attempting to consume the replayed nonce MUST fail
        let res = consume_request_nonce(device_id, nonce, now).await;
        assert!(res.is_err());
    }

    #[tokio::test]
    async fn test_verify_paired_request_v1_path_normalization() {
        use ed25519_dalek::{Signer, SigningKey};

        let signing_key = SigningKey::from_bytes(&[42u8; 32]);
        let public_key_hex = hex::encode(signing_key.verifying_key().to_bytes());
        let device_id = "test-companion-v1";

        register_paired_device_for_test(PairedDevice {
            id: device_id.to_string(),
            name: "Android Companion".to_string(),
            user_name: "Operator".to_string(),
            public_key: public_key_hex,
            decision_public_key: None,
            paired_at: "2026-10-19T00:00:00Z".to_string(),
            status: "active".to_string(),
        });

        let now = unix_timestamp_secs();
        let nonce1 = "nonce-android-test-123";

        // 1. Android companion signs full path with /v1
        let canonical_android = format!("GET:/v1/remote/oversight/pending:{}:{}", now, nonce1);
        let sig1 = hex::encode(signing_key.sign(canonical_android.as_bytes()).to_bytes());

        // Server receives request on route stripped by Axum nesting (/remote/oversight/pending)
        let res = verify_paired_request(
            device_id,
            "GET",
            "/remote/oversight/pending",
            now,
            nonce1,
            &sig1,
        )
        .await;
        assert!(
            res.is_ok(),
            "Signature with /v1 prefix should verify successfully against stripped path"
        );

        // 2. Client signs stripped path, verified against full /v1 path
        let nonce2 = "nonce-android-test-456";
        let canonical_stripped = format!("GET:/remote/agents/health:{}:{}", now, nonce2);
        let sig2 = hex::encode(signing_key.sign(canonical_stripped.as_bytes()).to_bytes());

        let res2 = verify_paired_request(
            device_id,
            "GET",
            "/v1/remote/agents/health",
            now,
            nonce2,
            &sig2,
        )
        .await;
        assert!(
            res2.is_ok(),
            "Signature without /v1 prefix should verify successfully against /v1 path"
        );
    }

    #[test]
    fn test_compute_action_hash_and_reason_hash_golden_vectors() {
        // Golden vector shared byte-for-byte with Android `RemoteProtocolAndParserTest.kt`
        assert_eq!(
            compute_action_hash("execute_shell", "Engine/a1", "Run cargo check"),
            "4c5aa7860915fcbe81c1bca59704f9c2df51950b54d2c29f8647edd7d43cd2a7"
        );
        assert_eq!(
            compute_reason_hash("  Not during maintenance window  "),
            "fa5ac2b948c3ee7fea77d1cf07278d0ec1b1119b4fe962228f0088cd900894b8"
        );
    }
}
