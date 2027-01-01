//! @docs ARCHITECTURE:Networking
//!
//! ### AI Context Alignment
//! - **Subsystem**: Sovereign Engine / HTTP Routes / remote
//!
//! ### ⚠️ Invariants & Non-Negotiables
//! - `[Structural]` Type-safe state handling and bounded execution without unhandled panics.
//!
//! ### 🔍 Debugging & Observability
//! - **Local Errors**: none
//! - **Telemetry Targets**: none declared

use crate::error::AppError;
use crate::state::AppState;
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use rand::Rng;
use std::net::IpAddr;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

pub use crate::security::remote_protocol::*;

fn ensure_bridge_enabled(state: &AppState) -> Result<(), AppError> {
    if !state
        .governance
        .remote_bridge_enabled
        .load(Ordering::Acquire)
    {
        return Err(AppError::Forbidden(
            "Remote companion bridge is currently disabled".to_string(),
        ));
    }
    Ok(())
}

fn server_listen_port() -> u16 {
    std::env::var("PORT")
        .ok()
        .and_then(|v| v.parse::<u16>().ok())
        .unwrap_or(8000)
}

fn is_tailscale_ipv4(ip: std::net::Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    a == 100 && (64..=127).contains(&b)
}

fn discover_network_endpoints() -> (String, String, u16) {
    let port = server_listen_port();
    let mut detected_lan: Option<String> = None;
    let mut detected_tailscale: Option<String> = None;

    if let Ok(ifaces) = local_ip_address::list_afinet_netifas() {
        for (_name, ip) in ifaces {
            let IpAddr::V4(v4) = ip else { continue };
            if v4.is_loopback() || v4.is_link_local() {
                continue;
            }
            if is_tailscale_ipv4(v4) && detected_tailscale.is_none() {
                detected_tailscale = Some(format!("{v4}:{port}"));
            } else if v4.is_private() && detected_lan.is_none() {
                detected_lan = Some(format!("{v4}:{port}"));
            }
        }
    }

    let lan_ip = std::env::var("LAN_IP")
        .or_else(|_| std::env::var("SOVEREIGN_NODE_IP"))
        .ok()
        .filter(|v| !v.trim().is_empty())
        .or(detected_lan)
        .unwrap_or_else(|| format!("127.0.0.1:{port}"));

    let tailscale_ip = std::env::var("TAILSCALE_IP")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .or(detected_tailscale)
        .unwrap_or_default();

    (lan_ip, tailscale_ip, port)
}

async fn record_remote_audit(
    state: &AppState,
    device_id: &str,
    user_name: &str,
    action: &str,
    details: serde_json::Value,
) {
    let params = serde_json::to_string(&details).unwrap_or_default();
    let user = if user_name.trim().is_empty() {
        None
    } else {
        Some(user_name.trim())
    };
    if let Err(err) = state
        .security
        .audit_trail
        .record(device_id, None, user, action, &params)
        .await
    {
        tracing::warn!("⚠️ [Remote Bridge] Failed to write Merkle audit record: {err}");
    }
}

/// GET /v1/remote/config
/// Returns authoritative remote bridge enablement state and discovered LAN/Tailscale endpoints.
#[tracing::instrument(skip(state), name = "remote::get_config")]
pub async fn get_remote_config(
    _admin: crate::middleware::auth::RequireAdmin,
    State(state): State<Arc<AppState>>,
) -> Result<Json<RemoteBridgeConfigResponse>, AppError> {
    let (lan_ip, tailscale_ip, server_port) = discover_network_endpoints();
    Ok(Json(RemoteBridgeConfigResponse {
        enabled: state
            .governance
            .remote_bridge_enabled
            .load(Ordering::Acquire),
        lan_ip,
        tailscale_ip,
        server_port,
    }))
}

/// PUT /v1/remote/config
/// Persists administrative enable/disable state for the Zero-Trust Remote Companion Bridge.
#[tracing::instrument(skip(state, payload), name = "remote::update_config")]
pub async fn update_remote_config(
    _admin: crate::middleware::auth::RequireAdmin,
    State(state): State<Arc<AppState>>,
    Json(payload): Json<RemoteBridgeConfigUpdate>,
) -> Result<Json<RemoteBridgeConfigResponse>, AppError> {
    let _lock = REMOTE_CONFIG_WRITE_LOCK.lock().await;
    let previous = state
        .governance
        .remote_bridge_enabled
        .swap(payload.enabled, Ordering::AcqRel);

    let state_for_save = state.clone();
    let save_res =
        tokio::task::spawn_blocking(move || state_for_save.try_save_governance_settings())
            .await
            .map_err(|err| {
                AppError::InternalServerError(format!("Governance save task failed: {err}"))
            })?;

    if let Err(err) = save_res {
        state
            .governance
            .remote_bridge_enabled
            .store(previous, Ordering::Release);
        return Err(err);
    }

    record_remote_audit(
        &state,
        "remote-bridge",
        "admin",
        "remote_bridge_toggled",
        serde_json::json!({
            "device_name": "Remote Companion Bridge",
            "user_name": "Administrator",
            "details": format!("Bridge enabled set to {} (was {})", payload.enabled, previous)
        }),
    )
    .await;

    let (lan_ip, tailscale_ip, server_port) = discover_network_endpoints();
    tracing::info!(
        "🛡️ [Remote Bridge] Bridge state updated: enabled={}",
        payload.enabled
    );
    Ok(Json(RemoteBridgeConfigResponse {
        enabled: payload.enabled,
        lan_ip,
        tailscale_ip,
        server_port,
    }))
}

/// GET /v1/remote/audit
/// Returns recent server-persisted Merkle audit trail entries for companion device events.
#[tracing::instrument(skip(state), name = "remote::get_audit_log")]
pub async fn get_remote_audit_log(
    _admin: crate::middleware::auth::RequireAdmin,
    State(state): State<Arc<AppState>>,
) -> Result<impl IntoResponse, AppError> {
    use sqlx::Row;
    let rows = match sqlx::query(
        "SELECT id, agent_id, action, params, timestamp FROM audit_trail \
         WHERE action IN ('remote_device_paired', 'remote_device_edited', 'remote_device_revoked', 'remote_bridge_toggled') \
         ORDER BY seq DESC LIMIT 50",
    )
    .fetch_all(&state.resources.pool)
    .await
    {
        Ok(r) => r,
        Err(err) => {
            tracing::warn!("⚠️ [Remote Bridge] Failed to query remote audit log: {err}");
            Vec::new()
        }
    };

    let entries: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|row| {
            let id: String = row.get("id");
            let device_id: String = row.get("agent_id");
            let action: String = row.get("action");
            let params_str: String = row.get("params");
            let timestamp: String = row.get("timestamp");
            let parsed = serde_json::from_str::<serde_json::Value>(&params_str)
                .unwrap_or_else(|_| serde_json::json!({}));
            let ui_action = match action.as_str() {
                "remote_device_paired" => "DEVICE_PAIRED",
                "remote_device_edited" => "DEVICE_EDITED",
                _ => "DEVICE_REVOKED",
            };
            serde_json::json!({
                "id": id,
                "action": ui_action,
                "deviceId": device_id,
                "deviceName": parsed.get("device_name").and_then(|v| v.as_str()).unwrap_or(&device_id),
                "userName": parsed.get("user_name").and_then(|v| v.as_str()).unwrap_or("Sovereign Operator"),
                "key": parsed.get("key").and_then(|v| v.as_str()),
                "details": parsed.get("details").and_then(|v| v.as_str()).unwrap_or(""),
                "timestamp": timestamp,
            })
        })
        .collect();

    Ok(Json(serde_json::json!({ "entries": entries })))
}

/// GET /v1/remote/pairing-token
/// Generates a single-use dynamic pairing challenge token using CSPRNG entropy for desktop QR display.
#[tracing::instrument(skip(state), name = "remote::generate_pairing_token")]
pub async fn generate_pairing_token(
    _admin: crate::middleware::auth::RequireAdmin,
    State(state): State<Arc<AppState>>,
) -> Result<Json<PairingTokenResponse>, AppError> {
    ensure_bridge_enabled(&state)?;
    cleanup_expired_tokens();
    if PAIRING_TOKENS.len() >= MAX_PAIRING_TOKENS {
        return Err(AppError::RateLimit(
            "Maximum active pairing tokens reached; wait for existing challenges to expire"
                .to_string(),
        ));
    }

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();

    let mut random_bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut random_bytes);
    let token = format!("TP-PAIR-{}", hex::encode(random_bytes));

    let challenge = PairingChallengeToken {
        _created_at: now,
        expires_at: now + 180,
    };

    PAIRING_TOKENS.insert(token.clone(), challenge);

    let (node_ip, _, _) = discover_network_endpoints();

    Ok(Json(PairingTokenResponse {
        token,
        expires_in_seconds: 180,
        node_ip,
    }))
}

/// GET /v1/remote/ping
/// Connection verification ping endpoint for companion mobile apps.
#[tracing::instrument(skip(state), name = "remote::ping")]
pub async fn ping_remote_node(
    State(state): State<Arc<AppState>>,
) -> Result<impl IntoResponse, AppError> {
    ensure_bridge_enabled(&state)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();

    Ok(Json(serde_json::json!({
        "status": "online",
        "node": "Tadpole OS Sovereign Engine",
        "timestamp": now
    })))
}

/// Hydrates paired companion devices from SQLite into memory on engine startup.
pub async fn load_paired_devices(pool: &sqlx::SqlitePool) -> Result<(), AppError> {
    let rows = sqlx::query(
        "SELECT id, name, user_name, public_key, decision_public_key, paired_at, status \
         FROM paired_devices WHERE status != 'revoked'",
    )
    .fetch_all(pool)
    .await?;

    for row in rows {
        use sqlx::Row;
        let device = PairedDevice {
            id: row.get("id"),
            name: row.get("name"),
            user_name: row.get("user_name"),
            public_key: row.get("public_key"),
            decision_public_key: row.try_get("decision_public_key").ok().flatten(),
            paired_at: row.get("paired_at"),
            status: row.get("status"),
        };
        PAIRED_DEVICES.insert(device.id.clone(), device);
    }
    tracing::info!(
        "📱 [Remote Bridge] Hydrated {} paired companion device(s) from SQLite",
        PAIRED_DEVICES.len()
    );
    Ok(())
}

/// POST /v1/remote/pair
/// Accepts pairing challenge token and registers new mobile device public key(s).
#[tracing::instrument(skip(state, payload), fields(device_id = %payload.device_id), name = "remote::pair_device")]
pub async fn pair_device(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<PairRequestPayload>,
) -> Result<impl IntoResponse, AppError> {
    ensure_bridge_enabled(&state)?;
    cleanup_expired_tokens();

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();

    if !payload.token.starts_with("TP-PAIR-") {
        return Err(AppError::BadRequest(
            "Invalid pairing challenge token format".to_string(),
        ));
    }

    let sanitized_device_id = crate::utils::security::sanitize_id(&payload.device_id);
    if sanitized_device_id.is_empty() {
        return Err(AppError::BadRequest(
            "Device ID cannot be empty or invalid".to_string(),
        ));
    }

    let session_verifying_key = validate_public_key_format(&payload.public_key)?;
    let (normalized_decision_key, decision_key_bytes) = match payload
        .decision_public_key
        .as_deref()
        .map(str::trim)
    {
        Some(key) if !key.is_empty() => {
            let vk = validate_public_key_format(key)?;
            if vk.to_bytes() == session_verifying_key.to_bytes() {
                return Err(AppError::BadRequest(
                        "Biometric decision public key must be distinct from the background session key"
                            .to_string(),
                    ));
            }
            (Some(key.to_string()), Some(vk.to_bytes()))
        }
        _ => (None, None),
    };

    let device_name = payload.device_name.trim();
    if device_name.is_empty() || device_name.len() > 128 {
        return Err(AppError::BadRequest(
            "Device name must contain 1-128 characters".to_string(),
        ));
    }
    if payload.user_name.len() > 128 {
        return Err(AppError::BadRequest(
            "User name cannot exceed 128 characters".to_string(),
        ));
    }

    // Validate and consume the single-use challenge BEFORE checking PAIRED_DEVICES
    // so unauthenticated callers cannot probe registered device IDs via 403 vs 401 responses.
    let token_entry = match PAIRING_TOKENS.remove(&payload.token) {
        Some((_, entry)) => entry,
        None => {
            return Err(AppError::Unauthorized(
                "Invalid, expired, or previously consumed pairing token".to_string(),
            ));
        }
    };

    if now > token_entry.expires_at {
        return Err(AppError::Unauthorized(
            "Pairing challenge token has expired".to_string(),
        ));
    }

    let _write_lock = PAIRED_DEVICE_WRITE_LOCK.lock().await;

    // Re-pairing Hijack Defense: compare canonical decoded 32-byte keys so formatting variants
    // match legitimately while any distinct key requires explicit prior revocation.
    if let Some(existing) = PAIRED_DEVICES.get(&sanitized_device_id) {
        let existing_session_bytes = validate_public_key_format(&existing.public_key)
            .ok()
            .map(|vk| vk.to_bytes());
        let existing_decision_bytes = existing
            .decision_public_key
            .as_deref()
            .and_then(|k| validate_public_key_format(k).ok())
            .map(|vk| vk.to_bytes());
        let session_changed = existing_session_bytes != Some(session_verifying_key.to_bytes());
        let decision_changed = existing_decision_bytes != decision_key_bytes;
        if session_changed || decision_changed {
            return Err(AppError::Forbidden(
                "Security violation: Re-pairing an existing device with a different public key is rejected without prior revocation.".to_string(),
            ));
        }
    }

    let is_update = PAIRED_DEVICES.contains_key(&sanitized_device_id);

    let device = PairedDevice {
        id: sanitized_device_id.clone(),
        name: device_name.to_string(),
        user_name: payload.user_name.trim().to_string(),
        public_key: payload.public_key.trim().to_string(),
        decision_public_key: normalized_decision_key,
        paired_at: format!("{}", now),
        status: "Authorized".to_string(),
    };

    // Persist to SQLite database for restart survivability first (RED-06)
    sqlx::query(
        "INSERT OR REPLACE INTO paired_devices \
         (id, name, user_name, public_key, decision_public_key, paired_at, status) \
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&sanitized_device_id)
    .bind(&device.name)
    .bind(&device.user_name)
    .bind(&device.public_key)
    .bind(&device.decision_public_key)
    .bind(&device.paired_at)
    .bind(&device.status)
    .execute(&state.resources.pool)
    .await
    .map_err(|e| {
        tracing::error!("Failed to persist paired device to database: {}", e);
        AppError::InternalServerError(format!("Database persistence error: {}", e))
    })?;

    PAIRED_DEVICES.insert(sanitized_device_id.clone(), device.clone());

    record_remote_audit(
        &state,
        &device.id,
        &device.user_name,
        "remote_device_paired",
        serde_json::json!({
            "device_name": device.name,
            "user_name": device.user_name,
            "key": device.public_key,
            "has_biometric_key": device.decision_public_key.is_some(),
            "details": if is_update { "Companion re-paired with verified key" } else { "Companion paired via dynamic QR challenge" }
        }),
    )
    .await;

    state.emit_event(serde_json::json!({
        "type": "remote:device_paired",
        "data": device
    }));

    if is_update {
        tracing::info!(
            "📱 [Remote Bridge] Re-paired/updated companion device: {} ({})",
            device.name,
            device.id
        );
    } else {
        tracing::info!(
            "📱 [Remote Bridge] Paired new companion device: {} ({})",
            device.name,
            device.id
        );
    }

    Ok((StatusCode::CREATED, Json(device)))
}

/// GET /v1/remote/devices
/// Returns list of authorized paired companion devices.
#[tracing::instrument(name = "remote::get_devices")]
pub async fn get_paired_devices(
    _admin: crate::middleware::auth::RequireAdmin,
) -> Result<impl IntoResponse, AppError> {
    let devices: Vec<PairedDevice> = PAIRED_DEVICES
        .iter()
        .map(|entry| entry.value().clone())
        .collect();
    Ok(Json(serde_json::json!({
        "devices": devices,
        "total": devices.len()
    })))
}

/// PUT /v1/remote/devices/:id
/// Updates administrator-controlled display metadata without altering key material.
#[tracing::instrument(skip(state, payload), fields(device_id = %id), name = "remote::update_device")]
pub async fn update_paired_device(
    _admin: crate::middleware::auth::RequireAdmin,
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(payload): Json<DeviceUpdatePayload>,
) -> Result<impl IntoResponse, AppError> {
    let sanitized_id = crate::utils::security::sanitize_id(&id);
    if sanitized_id.is_empty() {
        return Err(AppError::BadRequest("Invalid device ID".to_string()));
    }

    let device_name = payload.device_name.trim();
    if device_name.is_empty() || device_name.len() > 128 {
        return Err(AppError::BadRequest(
            "Device name must contain 1-128 characters".to_string(),
        ));
    }
    if payload.user_name.len() > 128 {
        return Err(AppError::BadRequest(
            "User name cannot exceed 128 characters".to_string(),
        ));
    }

    let _write_lock = PAIRED_DEVICE_WRITE_LOCK.lock().await;
    if !PAIRED_DEVICES.contains_key(&sanitized_id) {
        return Err(AppError::NotFound("Device ID not found".to_string()));
    }

    sqlx::query("UPDATE paired_devices SET name = ?, user_name = ? WHERE id = ?")
        .bind(device_name)
        .bind(payload.user_name.trim())
        .bind(&sanitized_id)
        .execute(&state.resources.pool)
        .await
        .map_err(|e| {
            tracing::error!("Failed to update paired device in database: {}", e);
            AppError::InternalServerError(format!("Database update error: {}", e))
        })?;

    let mut device = PAIRED_DEVICES
        .get_mut(&sanitized_id)
        .ok_or_else(|| AppError::NotFound("Device ID not found".to_string()))?;
    let prev_name = device.name.clone();
    device.name = device_name.to_string();
    device.user_name = payload.user_name.trim().to_string();
    let updated = device.clone();
    drop(device);

    record_remote_audit(
        &state,
        &updated.id,
        &updated.user_name,
        "remote_device_edited",
        serde_json::json!({
            "device_name": updated.name,
            "user_name": updated.user_name,
            "key": updated.public_key,
            "details": format!("Updated device metadata from \"{prev_name}\"")
        }),
    )
    .await;

    Ok(Json(updated))
}

/// POST /v1/remote/revoke/:id
/// Revokes authorization for a paired mobile device.
#[tracing::instrument(skip(state), fields(device_id = %id), name = "remote::revoke_device")]
pub async fn revoke_device(
    _admin: crate::middleware::auth::RequireAdmin,
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, AppError> {
    let sanitized_id = crate::utils::security::sanitize_id(&id);
    if sanitized_id.is_empty() {
        return Err(AppError::BadRequest("Invalid device ID".to_string()));
    }

    let _write_lock = PAIRED_DEVICE_WRITE_LOCK.lock().await;
    let existing = PAIRED_DEVICES
        .get(&sanitized_id)
        .map(|entry| entry.value().clone())
        .ok_or_else(|| AppError::NotFound("Device ID not found".to_string()))?;

    sqlx::query("UPDATE paired_devices SET status = 'revoked' WHERE id = ?")
        .bind(&sanitized_id)
        .execute(&state.resources.pool)
        .await
        .map_err(|e| {
            tracing::error!("Failed to persist device revocation to database: {}", e);
            AppError::InternalServerError(format!("Database revocation error: {}", e))
        })?;

    PAIRED_DEVICES.remove(&sanitized_id);

    record_remote_audit(
        &state,
        &existing.id,
        &existing.user_name,
        "remote_device_revoked",
        serde_json::json!({
            "device_name": existing.name,
            "user_name": existing.user_name,
            "key": existing.public_key,
            "details": "Companion device access revoked by administrator"
        }),
    )
    .await;

    tracing::info!(
        "🔒 [Remote Bridge] Revoked authorization for device: {}",
        sanitized_id
    );
    Ok(Json(
        serde_json::json!({ "status": "revoked", "id": sanitized_id }),
    ))
}

/// GET /v1/remote/agents/health
/// Returns real-time health telemetry status for all active agents in the swarm.
#[tracing::instrument(skip(state), name = "remote::get_agents_health")]
pub async fn get_remote_agents_health(
    State(state): State<Arc<AppState>>,
) -> Result<impl IntoResponse, AppError> {
    let engine_halted = state.comms.engine_stopped.load(Ordering::Acquire);
    let mut list = Vec::new();
    for entry in state.registry.agents.iter() {
        let agent = entry.value();
        let raw_status = agent.health.status.to_uppercase();
        let status = if engine_halted {
            "HALTED"
        } else {
            match raw_status.as_str() {
                "RUNNING" | "ACTIVE" | "THINKING" | "CODING" | "SPEAKING" => "RUNNING",
                "HALTED" | "STOPPED" | "FROZEN" => "HALTED",
                "ERROR" | "FAILED" => "ERROR",
                _ => "IDLE",
            }
        };
        let active_task = if engine_halted {
            "Engine dispatch paused (Emergency Freeze)".to_string()
        } else {
            agent.state.current_task.clone().unwrap_or_else(|| {
                if agent.identity.description.is_empty() {
                    format!("Role: {}", agent.identity.role)
                } else {
                    agent.identity.description.clone()
                }
            })
        };
        list.push(serde_json::json!({
            "id": agent.identity.id,
            "name": agent.identity.name,
            "status": status,
            "stepCount": agent.state.current_reasoning_turn,
            "activeTask": active_task
        }));
    }
    Ok(Json(serde_json::json!(list)))
}

fn extract_oversight_fields(oe: &crate::agent::types::OversightEntry) -> (String, String, String) {
    if let Some(tc) = &oe.tool_call {
        return (
            tc.skill.clone(),
            format!("{}/{}", tc.department, tc.agent_id),
            tc.description.clone(),
        );
    }
    if let Some(sp) = &oe.skill_proposal {
        return (
            format!("proposal:{:?}", sp.r#type).to_lowercase(),
            sp.name.clone(),
            sp.description.clone(),
        );
    }
    (
        "unknown_tool".to_string(),
        "Engine".to_string(),
        "Awaiting HITL verification".to_string(),
    )
}

/// GET /v1/remote/oversight/pending
/// Returns pending HITL oversight items for the mobile approval ledger.
#[tracing::instrument(skip(state), name = "remote::get_pending_oversight")]
pub async fn get_remote_pending_oversight(
    State(state): State<Arc<AppState>>,
) -> Result<impl IntoResponse, AppError> {
    let mut items = Vec::new();

    for entry in state.comms.oversight_queue.iter() {
        let oe = entry.value();
        let (tool_name, target, rationale) = extract_oversight_fields(oe);
        let action_hash = compute_action_hash(&tool_name, &target, &rationale);

        items.push(PendingOversightItem {
            id: oe.id.clone(),
            agent_name: oe
                .mission_id
                .clone()
                .unwrap_or_else(|| "System Agent".to_string()),
            tool_name,
            target_resource: target,
            rationale,
            timestamp: oe.created_at.clone(),
            action_hash,
        });
    }

    Ok(Json(items))
}

/// POST /v1/remote/oversight/trigger-test-item
/// Injects a real test mission approval item into oversight_log + oversight_queue (disabled in production).
#[tracing::instrument(skip(state), name = "remote::trigger_test_oversight_item")]
pub async fn trigger_test_oversight_item(
    State(state): State<Arc<AppState>>,
) -> Result<impl IntoResponse, AppError> {
    if crate::utils::security::is_production_env() {
        return Err(AppError::Forbidden(
            "Test oversight item injection is disabled in production environments".to_string(),
        ));
    }
    if state.comms.oversight_queue.len() >= 100 {
        return Err(AppError::RateLimit(
            "Oversight queue capacity reached for test item injection".to_string(),
        ));
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let test_id = format!("ovr-test-{}-{}", now, uuid::Uuid::new_v4().simple());
    let created_at = chrono::Utc::now().to_rfc3339();
    let tool_name = "deploy_prod_patch".to_string();
    let rationale = "Deploying zero-trust mobile bridge security update.".to_string();

    let entry = crate::agent::types::OversightEntry {
        id: test_id.clone(),
        mission_id: None,
        tool_call: Some(crate::agent::types::ToolCallAudit {
            id: test_id.clone(),
            mission_id: None,
            agent_id: "security-audit-swarm".to_string(),
            skill: tool_name.clone(),
            params: serde_json::json!({ "target": "server-rs" }),
            department: "Engine-Maintenance".to_string(),
            description: rationale.clone(),
            timestamp: created_at.clone(),
        }),
        skill_proposal: None,
        status: "pending".to_string(),
        created_at: created_at.clone(),
    };

    sqlx::query(
        "INSERT INTO oversight_log (id, mission_id, agent_id, entry_type, skill, params, status) \
         VALUES (?, NULL, ?, 'tool_call', ?, ?, 'pending')",
    )
    .bind(&test_id)
    .bind("security-audit-swarm")
    .bind(&tool_name)
    .bind(r#"{"target":"server-rs"}"#)
    .execute(&state.resources.pool)
    .await
    .map_err(AppError::Sqlx)?;

    let (item_tool, target_resource, item_rationale) = extract_oversight_fields(&entry);
    let action_hash = compute_action_hash(&item_tool, &target_resource, &item_rationale);
    state.comms.oversight_queue.insert(test_id.clone(), entry);

    let new_item = PendingOversightItem {
        id: test_id.clone(),
        agent_name: "System Agent".to_string(),
        tool_name: item_tool,
        target_resource,
        rationale: item_rationale,
        timestamp: created_at,
        action_hash,
    };

    tracing::info!(
        "🧪 [Remote Test] Inserted live pending oversight item: {}",
        test_id
    );

    Ok((StatusCode::CREATED, Json(new_item)))
}

/// POST /v1/remote/oversight/decide
/// Handles remote HITL approval/rejection with mandatory Ed25519 signature verification and action binding.
#[tracing::instrument(skip(state, headers, payload), fields(approval_id = %payload.approval_id, decision = %payload.decision), name = "remote::decide_oversight")]
pub async fn remote_decide_oversight(
    State(state): State<Arc<AppState>>,
    headers: axum::http::HeaderMap,
    Json(payload): Json<RemoteDecisionPayload>,
) -> Result<impl IntoResponse, AppError> {
    ensure_bridge_enabled(&state)?;

    if payload.decision != "approved" && payload.decision != "rejected" {
        return Err(AppError::BadRequest(
            "Decision must be exact lowercase 'approved' or 'rejected'".to_string(),
        ));
    }

    tracing::info!(
        "⚖️ [Remote Oversight] Received decision for {}: {} by {}",
        payload.approval_id,
        payload.decision,
        payload.decided_by
    );

    let device_id = headers
        .get("x-device-id")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| AppError::Unauthorized("X-Device-Id header is required".to_string()))?;

    // CRIT-3: Verify Ed25519 proof-of-possession BEFORE querying oversight_queue so
    // unauthenticated callers cannot probe active approval IDs or action_hash preimages.
    let verifying_key_hex = verify_remote_decision_signature(device_id, &payload)
        .await?
        .ok_or_else(|| {
            AppError::Unauthorized(
                "Paired-device signature verification returned no signing key".to_string(),
            )
        })?;
    tracing::info!(
        "🔒 [Remote Oversight] Verified Ed25519 decision signature from device {}",
        device_id
    );

    // Verify signed action_hash matches the live queued oversight entry before resolving
    if let Some(submitted_hash) = payload.action_hash.as_deref().map(str::trim) {
        if !submitted_hash.is_empty() {
            let queued = state
                .comms
                .oversight_queue
                .get(&payload.approval_id)
                .ok_or_else(|| {
                    AppError::NotFound("Oversight entry not found or already resolved".to_string())
                })?;
            let (tool, target, rationale) = extract_oversight_fields(queued.value());
            let expected_hash = compute_action_hash(&tool, &target, &rationale);
            if submitted_hash != expected_hash {
                return Err(AppError::Forbidden(
                    "Decision action_hash does not match the pending oversight request".to_string(),
                ));
            }
        }
    }

    let clean_reason = payload
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(500).collect::<String>());

    let decision = crate::agent::types::OversightDecision {
        decision: payload.decision.clone(),
        // The paired-device signature uses the remote protocol canonical form;
        // it has already been verified above and is not a browser ovs:v2 signature.
        signature: None,
        verifying_key: Some(verifying_key_hex.clone()),
        override_slot: None,
        timestamp: None,
        nonce: None,
        user_answer: clean_reason,
    };

    let response = crate::routes::oversight::resolve_verified_remote_oversight_decision(
        &state,
        &payload.approval_id,
        &decision,
        &verifying_key_hex,
        device_id,
    )
    .await?;

    Ok((StatusCode::OK, Json(response)))
}

/// Test-only visibility into the paired-device registry.
#[cfg(test)]
pub fn is_device_paired(device_id: &str) -> bool {
    PAIRED_DEVICES.contains_key(device_id)
}

#[cfg(test)]
pub(crate) fn register_paired_device_for_test(device: PairedDevice) {
    PAIRED_DEVICES.insert(device.id.clone(), device);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_generate_pairing_token_entropy() {
        let state = Arc::new(AppState::new_minimal_mock().await);
        let res1 =
            generate_pairing_token(crate::middleware::auth::RequireAdmin, State(state.clone()))
                .await;
        let res2 =
            generate_pairing_token(crate::middleware::auth::RequireAdmin, State(state)).await;
        assert!(res1.is_ok());
        assert!(res2.is_ok());

        let t1 = res1.unwrap().0.token;
        let t2 = res2.unwrap().0.token;

        assert_ne!(t1, t2);
        assert!(t1.starts_with("TP-PAIR-"));
        assert_eq!(t1.len(), 8 + 64); // Prefix TP-PAIR- (8) + 32 bytes hex (64)
        assert!(t2.starts_with("TP-PAIR-"));
        assert_eq!(t2.len(), 8 + 64);
    }

    #[tokio::test]
    async fn test_pair_device_rejects_fabricated_token() {
        let state = Arc::new(AppState::new_mock().await);
        let payload = PairRequestPayload {
            token: "TP-PAIR-FABRICATED-TOKEN-123456789".to_string(),
            device_id: "test-device-01".to_string(),
            device_name: "Attacker Phone".to_string(),
            user_name: "Attacker".to_string(),
            public_key: "ed25519:1234567890".to_string(),
            decision_public_key: None,
        };

        let result = pair_device(State(state), Json(payload)).await;
        assert!(result.is_err());
        assert!(!is_device_paired("test-device-01"));
    }

    #[tokio::test]
    async fn test_pair_device_single_use_and_expiration() {
        let state = Arc::new(AppState::new_mock().await);
        let test_sk = ed25519_dalek::SigningKey::from_bytes(&[0x11; 32]);
        let valid_pubkey = format!(
            "ed25519:{}",
            hex::encode(test_sk.verifying_key().to_bytes())
        );

        // 1. Generate valid challenge token
        let token_str = format!("TP-PAIR-{}", hex::encode([0xab; 32]));
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        PAIRING_TOKENS.insert(
            token_str.clone(),
            PairingChallengeToken {
                _created_at: now,
                expires_at: now + 180,
            },
        );

        let payload = PairRequestPayload {
            token: token_str.clone(),
            device_id: "valid-device-99".to_string(),
            device_name: "Valid Android Phone".to_string(),
            user_name: "Test Operator".to_string(),
            public_key: valid_pubkey,
            decision_public_key: None,
        };

        // First pairing attempt MUST succeed
        let res1 = pair_device(State(state.clone()), Json(payload.clone())).await;
        assert!(res1.is_ok());
        assert!(is_device_paired("valid-device-99"));

        // Second pairing attempt with same single-use token MUST fail
        let res2 = pair_device(State(state), Json(payload)).await;
        assert!(res2.is_err());
    }

    #[tokio::test]
    async fn test_pair_device_expired_token_rejected() {
        let state = Arc::new(AppState::new_mock().await);
        let test_sk = ed25519_dalek::SigningKey::from_bytes(&[0x22; 32]);
        let valid_pubkey = format!(
            "ed25519:{}",
            hex::encode(test_sk.verifying_key().to_bytes())
        );

        let token_str = format!("TP-PAIR-{}", hex::encode([0xcd; 32]));
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        // Expired token (10 seconds ago)
        PAIRING_TOKENS.insert(
            token_str.clone(),
            PairingChallengeToken {
                _created_at: now - 190,
                expires_at: now - 10,
            },
        );

        let payload = PairRequestPayload {
            token: token_str,
            device_id: "expired-device-01".to_string(),
            device_name: "Expired Phone".to_string(),
            user_name: "Test Operator".to_string(),
            public_key: valid_pubkey,
            decision_public_key: None,
        };

        let res = pair_device(State(state), Json(payload)).await;
        assert!(res.is_err());
        assert!(!is_device_paired("expired-device-01"));
    }

    #[tokio::test]
    async fn test_pair_device_invalid_public_key() {
        let state = Arc::new(AppState::new_mock().await);
        let token_str = format!("TP-PAIR-{}", hex::encode([0xef; 32]));
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        PAIRING_TOKENS.insert(
            token_str.clone(),
            PairingChallengeToken {
                _created_at: now,
                expires_at: now + 180,
            },
        );

        let payload = PairRequestPayload {
            token: token_str.clone(),
            device_id: "invalid-key-device".to_string(),
            device_name: "Short Key Phone".to_string(),
            user_name: "Test Operator".to_string(),
            public_key: "short".to_string(), // Invalid key length (< 16 chars)
            decision_public_key: None,
        };

        let res = pair_device(State(state), Json(payload)).await;
        assert!(res.is_err());
        assert!(PAIRING_TOKENS.contains_key(&token_str));
    }

    #[tokio::test]
    async fn test_cleanup_expired_tokens_sweep() {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        PAIRING_TOKENS.insert(
            "TP-PAIR-EXPIRED-SWEEP".to_string(),
            PairingChallengeToken {
                _created_at: now - 200,
                expires_at: now - 20,
            },
        );
        PAIRING_TOKENS.insert(
            "TP-PAIR-ACTIVE-SWEEP".to_string(),
            PairingChallengeToken {
                _created_at: now,
                expires_at: now + 180,
            },
        );

        cleanup_expired_tokens();

        assert!(!PAIRING_TOKENS.contains_key("TP-PAIR-EXPIRED-SWEEP"));
        assert!(PAIRING_TOKENS.contains_key("TP-PAIR-ACTIVE-SWEEP"));
    }

    #[tokio::test]
    async fn test_revoke_device() {
        let state = Arc::new(AppState::new_mock().await);
        let signing_key = ed25519_dalek::SigningKey::from_bytes(&[0x42; 32]);
        let pubkey_hex = format!(
            "ed25519:{}",
            hex::encode(signing_key.verifying_key().to_bytes())
        );

        let device = PairedDevice {
            id: "revokable-dev-01".to_string(),
            name: "Revokable Device".to_string(),
            user_name: "Test Operator".to_string(),
            public_key: pubkey_hex,
            decision_public_key: None,
            paired_at: "1000".to_string(),
            status: "Authorized".to_string(),
        };

        PAIRED_DEVICES.insert("revokable-dev-01".to_string(), device);
        assert!(is_device_paired("revokable-dev-01"));

        let res = revoke_device(
            crate::middleware::auth::RequireAdmin,
            State(state),
            Path("revokable-dev-01".to_string()),
        )
        .await;
        assert!(res.is_ok());
        assert!(!is_device_paired("revokable-dev-01"));
    }

    #[tokio::test]
    async fn test_remote_decide_oversight_ed25519_signature_verification() {
        use ed25519_dalek::Signer;

        let signing_key = ed25519_dalek::SigningKey::from_bytes(&[0x77; 32]);
        let verifying_key_hex = format!(
            "ed25519:{}",
            hex::encode(signing_key.verifying_key().to_bytes())
        );

        let device_id = "signed-device-123";
        PAIRED_DEVICES.insert(
            device_id.to_string(),
            PairedDevice {
                id: device_id.to_string(),
                name: "Signed Test Companion".to_string(),
                user_name: "Test Operator".to_string(),
                public_key: verifying_key_hex,
                decision_public_key: None,
                paired_at: "1000".to_string(),
                status: "Authorized".to_string(),
            },
        );

        let approval_id = "ovr-test-sign-999";
        let decision_str = "approved";
        let timestamp = unix_timestamp_secs();
        let nonce = "decision-nonce-valid-0001";

        let canonical_msg = format!("{}:{}:{}:{}", approval_id, decision_str, timestamp, nonce);
        let signature = signing_key.sign(canonical_msg.as_bytes());
        let sig_hex = hex::encode(signature.to_bytes());

        let payload_valid = RemoteDecisionPayload {
            approval_id: approval_id.to_string(),
            decision: decision_str.to_string(),
            decided_by: device_id.to_string(),
            signature: Some(sig_hex),
            timestamp,
            nonce: nonce.to_string(),
            action_hash: None,
            reason: None,
        };

        // Valid signature payload passes proof-of-possession verification.
        let res_valid = verify_remote_decision_signature(device_id, &payload_valid).await;
        assert!(res_valid.is_ok());

        // Tampered payload with wrong signature should fail verification
        let payload_invalid = RemoteDecisionPayload {
            approval_id: approval_id.to_string(),
            decision: decision_str.to_string(),
            decided_by: device_id.to_string(),
            signature: Some(hex::encode([0x00; 64])),
            timestamp,
            nonce: "decision-nonce-invalid-0002".to_string(),
            action_hash: None,
            reason: None,
        };

        let res_invalid = verify_remote_decision_signature(device_id, &payload_invalid).await;
        assert!(res_invalid.is_err());
    }

    #[tokio::test]
    async fn test_split_biometric_key_rejects_session_key_on_decision() {
        use ed25519_dalek::Signer;

        let session_sk = ed25519_dalek::SigningKey::from_bytes(&[0x31; 32]);
        let biometric_sk = ed25519_dalek::SigningKey::from_bytes(&[0x32; 32]);
        let device_id = "split-key-device-01";

        PAIRED_DEVICES.insert(
            device_id.to_string(),
            PairedDevice {
                id: device_id.to_string(),
                name: "Split Key Pixel".to_string(),
                user_name: "Operator".to_string(),
                public_key: format!(
                    "ed25519:{}",
                    hex::encode(session_sk.verifying_key().to_bytes())
                ),
                decision_public_key: Some(format!(
                    "ed25519:{}",
                    hex::encode(biometric_sk.verifying_key().to_bytes())
                )),
                paired_at: "1000".to_string(),
                status: "Authorized".to_string(),
            },
        );

        let ts = unix_timestamp_secs();
        let action_hash = compute_action_hash("deploy_prod_patch", "Engine/a1", "Deploy fix");
        let nonce_bad = "split-key-nonce-session-001";
        let msg_bad = format!("ovr-1:approved:{ts}:{nonce_bad}:{action_hash}");
        let bad_payload = RemoteDecisionPayload {
            approval_id: "ovr-1".to_string(),
            decision: "approved".to_string(),
            decided_by: device_id.to_string(),
            signature: Some(hex::encode(session_sk.sign(msg_bad.as_bytes()).to_bytes())),
            timestamp: ts,
            nonce: nonce_bad.to_string(),
            action_hash: Some(action_hash.clone()),
            reason: None,
        };
        assert!(
            verify_remote_decision_signature(device_id, &bad_payload)
                .await
                .is_err(),
            "Session key must never be accepted when a biometric decision_public_key is registered"
        );

        let nonce_ok = "split-key-nonce-biometric-002";
        let msg_ok = format!("ovr-1:approved:{ts}:{nonce_ok}:{action_hash}");
        let ok_payload = RemoteDecisionPayload {
            approval_id: "ovr-1".to_string(),
            decision: "approved".to_string(),
            decided_by: device_id.to_string(),
            signature: Some(hex::encode(biometric_sk.sign(msg_ok.as_bytes()).to_bytes())),
            timestamp: ts,
            nonce: nonce_ok.to_string(),
            action_hash: Some(action_hash),
            reason: None,
        };
        assert!(verify_remote_decision_signature(device_id, &ok_payload)
            .await
            .is_ok());
    }

    #[tokio::test]
    async fn test_disabled_bridge_blocks_remote_traffic_and_health_reflects_halt() {
        let state = Arc::new(AppState::new_minimal_mock().await);
        state
            .governance
            .remote_bridge_enabled
            .store(false, Ordering::Release);

        assert!(ping_remote_node(State(state.clone())).await.is_err());
        assert!(generate_pairing_token(
            crate::middleware::auth::RequireAdmin,
            State(state.clone())
        )
        .await
        .is_err());

        // Verify engine_stopped latch surfaces HALTED on remote health endpoint
        let mut agent = crate::agent::types::EngineAgent::default();
        agent.identity.id = "halt-test-agent".to_string();
        agent.identity.name = "Halt Probe".to_string();
        agent.health.status = "idle".to_string();
        state
            .registry
            .agents
            .insert(agent.identity.id.clone(), agent);
        state.comms.engine_stopped.store(true, Ordering::Release);

        let resp = get_remote_agents_health(State(state))
            .await
            .unwrap()
            .into_response();
        let body = axum::body::to_bytes(resp.into_body(), 1024 * 64)
            .await
            .unwrap();
        let parsed: Vec<serde_json::Value> = serde_json::from_slice(&body).unwrap();
        let probe = parsed
            .iter()
            .find(|a| a["id"] == "halt-test-agent")
            .expect("agent present");
        assert_eq!(probe["status"], "HALTED");
    }

    #[tokio::test]
    async fn test_pair_rejects_identical_session_and_decision_keys() {
        let state = Arc::new(AppState::new_mock().await);
        let sk = ed25519_dalek::SigningKey::from_bytes(&[0x55; 32]);
        let pk = format!("ed25519:{}", hex::encode(sk.verifying_key().to_bytes()));
        let token = format!("TP-PAIR-{}", hex::encode([0x56; 32]));
        let now = unix_timestamp_secs();
        PAIRING_TOKENS.insert(
            token.clone(),
            PairingChallengeToken {
                _created_at: now,
                expires_at: now + 180,
            },
        );
        let payload = PairRequestPayload {
            token,
            device_id: "same-key-device".to_string(),
            device_name: "Same Key Phone".to_string(),
            user_name: "Op".to_string(),
            public_key: pk.clone(),
            decision_public_key: Some(pk),
        };
        let res = pair_device(State(state), Json(payload)).await;
        assert!(
            res.is_err(),
            "Identical session and biometric keys must be rejected"
        );
    }

    #[tokio::test]
    async fn test_decide_prevents_unauth_oracle_and_signs_reason() {
        use axum::http::HeaderMap;
        use ed25519_dalek::Signer;

        let state = Arc::new(AppState::new_minimal_mock().await);

        // 1. Unauthenticated caller with fake device_id gets 401 (NOT 404/403 oracle)
        let mut bad_headers = HeaderMap::new();
        bad_headers.insert("x-device-id", "unpaired-probe".parse().unwrap());
        let probe_payload = RemoteDecisionPayload {
            approval_id: "nonexistent-id".to_string(),
            decision: "approved".to_string(),
            decided_by: "unpaired-probe".to_string(),
            signature: Some(hex::encode([0u8; 64])),
            timestamp: unix_timestamp_secs(),
            nonce: "probe-nonce-00000001".to_string(),
            action_hash: Some("0".repeat(64)),
            reason: None,
        };
        let err = remote_decide_oversight(State(state.clone()), bad_headers, Json(probe_payload))
            .await
            .err()
            .expect("must fail");
        assert_eq!(err.status_code(), StatusCode::UNAUTHORIZED);

        // 2. Dual-key device cannot omit action_hash or tamper with reason
        let session_sk = ed25519_dalek::SigningKey::from_bytes(&[0x61; 32]);
        let bio_sk = ed25519_dalek::SigningKey::from_bytes(&[0x62; 32]);
        let device_id = "reason-bound-dev-01";
        PAIRED_DEVICES.insert(
            device_id.to_string(),
            PairedDevice {
                id: device_id.to_string(),
                name: "Reason Test".to_string(),
                user_name: "Op".to_string(),
                public_key: format!(
                    "ed25519:{}",
                    hex::encode(session_sk.verifying_key().to_bytes())
                ),
                decision_public_key: Some(format!(
                    "ed25519:{}",
                    hex::encode(bio_sk.verifying_key().to_bytes())
                )),
                paired_at: "1000".to_string(),
                status: "Authorized".to_string(),
            },
        );
        let ts = unix_timestamp_secs();
        let ah = compute_action_hash("execute_shell", "Engine/a1", "Run cargo check");

        // Omitting action_hash rejected
        let no_hash = RemoteDecisionPayload {
            approval_id: "ovr-r1".to_string(),
            decision: "rejected".to_string(),
            decided_by: device_id.to_string(),
            signature: Some(hex::encode([1u8; 64])),
            timestamp: ts,
            nonce: "reason-nonce-0000001".to_string(),
            action_hash: None,
            reason: None,
        };
        assert!(verify_remote_decision_signature(device_id, &no_hash)
            .await
            .is_err());

        // Signed with reason "Unsafe", tampered to "Safe" MUST fail
        let rh = compute_reason_hash("Unsafe");
        let canonical = format!("ovr-r1:rejected:{ts}:reason-nonce-0000002:{ah}:{rh}");
        let sig = hex::encode(bio_sk.sign(canonical.as_bytes()).to_bytes());
        let tampered_reason = RemoteDecisionPayload {
            approval_id: "ovr-r1".to_string(),
            decision: "rejected".to_string(),
            decided_by: device_id.to_string(),
            signature: Some(sig.clone()),
            timestamp: ts,
            nonce: "reason-nonce-0000002".to_string(),
            action_hash: Some(ah.clone()),
            reason: Some("Safe".to_string()),
        };
        assert!(
            verify_remote_decision_signature(device_id, &tampered_reason)
                .await
                .is_err()
        );

        // Original matching reason passes
        let valid_reason = RemoteDecisionPayload {
            reason: Some("Unsafe".to_string()),
            ..tampered_reason
        };
        assert!(verify_remote_decision_signature(device_id, &valid_reason)
            .await
            .is_ok());

        // 3. paired_device_guard_with_state returns 403 when bridge disabled
        use axum::{body::Body, http::Request, routing::get, Router};
        use tower::ServiceExt;
        state
            .governance
            .remote_bridge_enabled
            .store(false, Ordering::Release);
        let guarded_app = Router::new()
            .route("/remote/agents/health", get(|| async { StatusCode::OK }))
            .route_layer(axum::middleware::from_fn_with_state(
                state.clone(),
                crate::middleware::paired_device_guard_with_state,
            ));
        let req = Request::builder()
            .uri("/remote/agents/health")
            .body(Body::empty())
            .unwrap();
        let resp = guarded_app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn test_device_management_requires_admin_role() {
        use axum::{
            body::Body,
            http::{header, Request, StatusCode},
            middleware::from_fn_with_state,
            routing::get,
            Router,
        };
        use tower::ServiceExt;

        let state = Arc::new(AppState::new_minimal_mock().await);

        let app = Router::new()
            .route("/v1/remote/pairing-token", get(generate_pairing_token))
            .route("/v1/remote/devices", get(get_paired_devices))
            .layer(from_fn_with_state(
                state.clone(),
                crate::middleware::auth::validate_token,
            ))
            .with_state(state.clone());

        // 1. Deploy token MUST be rejected with 403 Forbidden (administrative role required)
        let req_deploy = Request::builder()
            .uri("/v1/remote/pairing-token")
            .header(header::AUTHORIZATION, "Bearer test-token")
            .body(Body::empty())
            .unwrap();
        let res_deploy = app.clone().oneshot(req_deploy).await.unwrap();
        assert_eq!(res_deploy.status(), StatusCode::FORBIDDEN);

        // 2. Unauthenticated / invalid token MUST be rejected with 401 Unauthorized
        let req_unauth = Request::builder()
            .uri("/v1/remote/pairing-token")
            .header(header::AUTHORIZATION, "Bearer invalid-token")
            .body(Body::empty())
            .unwrap();
        let res_unauth = app.clone().oneshot(req_unauth).await.unwrap();
        assert_eq!(res_unauth.status(), StatusCode::UNAUTHORIZED);

        // 3. Admin token MUST be accepted with 200 OK
        let req_admin = Request::builder()
            .uri("/v1/remote/pairing-token")
            .header(header::AUTHORIZATION, "Bearer test-admin-token")
            .body(Body::empty())
            .unwrap();
        let res_admin = app.oneshot(req_admin).await.unwrap();
        assert_eq!(res_admin.status(), StatusCode::OK);
    }
}
