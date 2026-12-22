//! @docs ARCHITECTURE:Agent
//!
//! ### AI Context Alignment
//! - **Subsystem**: Sovereign Engine / Agent Runner / tests_skills_sandbox
//!
//! ### AI Assist Note
//! - Tier 2 sandboxed workspace skill verification using ephemeral tempdirs,
//!   ScriptSkillsRegistry, Bm25MemoryEngine, and an in-process Axum mock OpenAI server.
//!
//! ### 🔍 Debugging & Observability
//! - **Local Errors**: none
//! - **Telemetry Targets**: none declared

use super::persistence::save_agent_db;
use super::runner::{AgentRunner, PLANE2_DEPARTMENT_MARKER};
use super::script_skills::{parse_skill_md, ScriptSkillsRegistry};
use super::types::{EngineAgent, ExecutionMode, ModelConfig, ModelProvider, TaskPayload};
use crate::error::AppError;
use crate::services::bm25_memory::Bm25MemoryEngine;
use crate::state::AppState;
use axum::{extract::State, routing::post, Json, Router};
use parking_lot::Mutex;
use serde::Serialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tempfile::tempdir;

#[derive(Default)]
struct SkillMockRecorder {
    calls: Mutex<Vec<String>>,
}

#[derive(Serialize)]
struct SkillLoadRecord {
    skill_dir: String,
    parsed_ok: bool,
    loaded_in_registry: bool,
    body_chars: usize,
    collides_with_manifest: bool,
}

#[derive(Serialize)]
struct SkillsTier2Scorecard {
    schema_version: u32,
    tier: &'static str,
    total_skill_dirs: usize,
    loaded_count: usize,
    failed_count: usize,
    manifest_collisions: Vec<String>,
    codec_strict_frontmatter: bool,
    bm25_precision_passed: bool,
    plane1_dispatch_ok: bool,
    plane2_blocked_zero_calls: bool,
    records: Vec<SkillLoadRecord>,
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

async fn handle_skill_mock(
    State(rec): State<Arc<SkillMockRecorder>>,
    Json(body): Json<serde_json::Value>,
) -> Json<serde_json::Value> {
    let text = body
        .get("messages")
        .and_then(|m| m.as_array())
        .map(|msgs| {
            msgs.iter()
                .filter_map(|m| m.get("content").and_then(|c| c.as_str()))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default();
    rec.calls.lock().push(text);
    Json(serde_json::json!({
        "choices": [{
            "message": {"role": "assistant", "content": "Sandbox skill execution receipt."},
            "finish_reason": "stop"
        }],
        "usage": {"prompt_tokens": 10, "completion_tokens": 6, "total_tokens": 16}
    }))
}

async fn spawn_skill_mock_server() -> (String, Arc<SkillMockRecorder>, tokio::task::JoinHandle<()>)
{
    let rec = Arc::new(SkillMockRecorder::default());
    let app = Router::new()
        .route("/v1/chat/completions", post(handle_skill_mock))
        .with_state(Arc::clone(&rec));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind loopback mock server");
    let addr = listener.local_addr().expect("mock addr");
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://{addr}/v1"), rec, handle)
}

fn mirror_skills_to_sandbox(src_skills: &Path, dst_root: &Path) -> std::io::Result<Vec<String>> {
    let dst = dst_root.join(".agent").join("skills");
    std::fs::create_dir_all(&dst)?;
    let mut names = Vec::new();
    for entry in std::fs::read_dir(src_skills)?.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        let src_md = path.join("SKILL.md");
        if src_md.is_file() {
            let target_dir = dst.join(&name);
            std::fs::create_dir_all(&target_dir)?;
            std::fs::copy(&src_md, target_dir.join("SKILL.md"))?;
            names.push(name);
        }
    }
    names.sort();
    Ok(names)
}

fn read_manifest_name(manifest: &Path) -> Option<String> {
    let raw = std::fs::read_to_string(manifest).ok()?;
    let val: serde_json::Value = serde_json::from_str(&raw).ok()?;
    val.get("name").and_then(|v| v.as_str()).map(str::to_string)
}

fn collect_manifest_names(root: &Path) -> HashSet<String> {
    let mut out = HashSet::new();
    for rel in ["data/skills", "server-rs/data/skills"] {
        let Ok(entries) = std::fs::read_dir(root.join(rel)) else {
            continue;
        };
        for entry in entries.flatten() {
            if let Some(name) = read_manifest_name(&entry.path().join("skill.json")) {
                out.insert(name);
            }
        }
    }
    out
}

fn evaluate_skill_bm25_probes(skills_dir: &Path) -> (bool, Vec<(String, Vec<String>)>) {
    let engine = Bm25MemoryEngine::new(vec![skills_dir.to_path_buf()]);
    let probes = [
        ("Plane 1 worktree sandbox fast-gate", "plane1-lifecycle"),
        ("ADG v2 witness manifest lint-headers", "adg-governance"),
        ("A2A Web3 vault capability key rotation", "a2a-protocol"),
        (
            "LanceDB cosine similarity deduplication",
            "vector-memory-lancedb",
        ),
    ];
    let mut all_ok = true;
    let mut details = Vec::new();
    for (query, expected_dir) in probes {
        let hits = engine.search(query, 5);
        let paths: Vec<String> = hits.iter().map(|h| h.relative_path.clone()).collect();
        let matched = paths.iter().take(3).any(|p| p.contains(expected_dir));
        if !matched {
            all_ok = false;
        }
        details.push((format!("{query} -> {expected_dir}"), paths));
    }
    (all_ok, details)
}

fn build_skill_agent(id: &str, department: &str, skills: Vec<&str>, base_url: &str) -> EngineAgent {
    let mut agent = EngineAgent::default();
    agent.identity.id = id.to_string();
    agent.identity.name = format!("Skill Sandbox {id}");
    agent.identity.department = department.to_string();
    agent.economics.budget_usd = 5.0;
    agent.capabilities.skills = skills.into_iter().map(str::to_string).collect();
    agent.models.model = ModelConfig {
        provider: ModelProvider::Openai,
        model_id: "gpt-4o-mini".to_string(),
        api_key: Some("sandbox-key".to_string()),
        base_url: Some(base_url.to_string()),
        reasoning_depth: Some(1),
        input_cost_per_m: Some(0.0),
        output_cost_per_m: Some(0.0),
        ..Default::default()
    };
    agent
}

fn build_skill_payload(base_url: &str) -> TaskPayload {
    TaskPayload {
        message: "Summarize active skill verification steps.".to_string(),
        provider: Some(ModelProvider::Openai),
        model_id: Some("gpt-4o-mini".to_string()),
        api_key: Some("sandbox-key".to_string()),
        base_url: Some(base_url.to_string()),
        safe_mode: Some(true),
        execution_mode: Some(ExecutionMode::Chat),
        skip_socratic_gate: Some(true),
        ..Default::default()
    }
}

async fn run_plane_dispatch_checks(sandbox_root: &Path) -> (bool, bool) {
    let (base_url, rec, server) = spawn_skill_mock_server().await;
    let mut mock_state = AppState::new_minimal_mock().await;
    mock_state.base_dir = sandbox_root.to_path_buf();
    let state = Arc::new(mock_state);
    let runner = AgentRunner::new(Arc::clone(&state));

    let mut p1 = build_skill_agent(
        "skill-p1",
        "Plane 1: Engine-Maintenance",
        vec!["adg-governance", "rust-pro"],
        &base_url,
    );
    save_agent_db(&state.resources.pool, &mut p1)
        .await
        .expect("save p1");
    state.registry.agents.insert(p1.identity.id.clone(), p1);
    let p1_ok = runner
        .run_with_output("skill-p1".to_string(), build_skill_payload(&base_url))
        .await
        .is_ok();

    rec.calls.lock().clear();
    let mut p2 = build_skill_agent(
        "skill-p2",
        PLANE2_DEPARTMENT_MARKER,
        vec!["digital-twin-voice", "smb-data-ingestion"],
        &base_url,
    );
    save_agent_db(&state.resources.pool, &mut p2)
        .await
        .expect("save p2");
    state.registry.agents.insert(p2.identity.id.clone(), p2);
    let p2_err = runner
        .run_with_output("skill-p2".to_string(), build_skill_payload(&base_url))
        .await;
    let p2_blocked = matches!(p2_err, Err(AppError::Forbidden(_))) && rec.calls.lock().is_empty();
    server.abort();
    (p1_ok, p2_blocked)
}

#[test]
fn test_tier2_skill_codec_strict_leading_frontmatter_probe() {
    let non_leading = "# Title\n---\nname: accidental\ndescription: body rule\n---\nBody";
    let strict = std::env::var("SKILLS_STRICT").as_deref() == Ok("1");
    let rejected = parse_skill_md(non_leading).is_none();
    if strict {
        assert!(
            rejected,
            "Strict mode: parse_skill_md must reject non-leading `---` horizontal rules"
        );
    }
}

#[tokio::test]
async fn test_tier2_skills_bm25_retrieval_precision() {
    let (all_ok, details) = evaluate_skill_bm25_probes(&repo_root().join(".agent/skills"));
    for (probe, hits) in &details {
        println!("[Tier2][SkillsBM25] {probe} => {hits:?}");
    }
    assert!(
        all_ok,
        "BM25 skill retrieval failed top-3 precision: {details:?}"
    );
}

fn evaluate_skill_records(
    skills_dir: &Path,
    skill_dirs: &[String],
    registry: &ScriptSkillsRegistry,
    manifests: &HashSet<String>,
) -> Vec<SkillLoadRecord> {
    skill_dirs
        .iter()
        .map(|dir_name| {
            let raw = std::fs::read_to_string(skills_dir.join(dir_name).join("SKILL.md"))
                .unwrap_or_default();
            let parsed = parse_skill_md(&raw);
            let body_chars = parsed
                .as_ref()
                .and_then(|s| s.full_instructions.as_ref())
                .map(String::len)
                .unwrap_or(0);
            SkillLoadRecord {
                skill_dir: dir_name.clone(),
                parsed_ok: parsed.is_some(),
                loaded_in_registry: registry.skills.contains_key(dir_name),
                body_chars,
                collides_with_manifest: manifests.contains(dir_name),
            }
        })
        .collect()
}

fn finalize_skills_scorecard(
    root: &Path,
    records: Vec<SkillLoadRecord>,
    bm25_ok: bool,
    p1_ok: bool,
    p2_blocked: bool,
) -> SkillsTier2Scorecard {
    let codec_strict = parse_skill_md("# Title\n---\nname: accidental\n---\nBody").is_none();
    let collisions = records
        .iter()
        .filter(|r| r.collides_with_manifest)
        .map(|r| r.skill_dir.clone())
        .collect();
    let loaded_count = records.iter().filter(|r| r.loaded_in_registry).count();
    let scorecard = SkillsTier2Scorecard {
        schema_version: 1,
        tier: "tier2_skills_sandbox_registry_and_replay",
        total_skill_dirs: records.len(),
        loaded_count,
        failed_count: records.len().saturating_sub(loaded_count),
        manifest_collisions: collisions,
        codec_strict_frontmatter: codec_strict,
        bm25_precision_passed: bm25_ok,
        plane1_dispatch_ok: p1_ok,
        plane2_blocked_zero_calls: p2_blocked,
        records,
    };
    let _ = std::fs::create_dir_all(root.join(".tmp"));
    let report_path = root.join(".tmp/skills_tier2_report.json");
    std::fs::write(
        &report_path,
        serde_json::to_string_pretty(&scorecard).expect("serialize"),
    )
    .expect("write skills tier2 report");
    println!(
        "[Tier2][Skills] Total={} loaded={} failed={} | collisions={:?} | codec_strict={} | bm25_ok={} | p1_ok={} | p2_blocked={}",
        scorecard.total_skill_dirs,
        scorecard.loaded_count,
        scorecard.failed_count,
        scorecard.manifest_collisions,
        scorecard.codec_strict_frontmatter,
        scorecard.bm25_precision_passed,
        scorecard.plane1_dispatch_ok,
        scorecard.plane2_blocked_zero_calls
    );
    scorecard
}

#[tokio::test]
async fn test_tier2_skills_sandbox_scorecard() {
    let root = repo_root();
    let skills_dir = root.join(".agent/skills");
    let sandbox = tempdir().expect("create skills sandbox");
    let skill_dirs = mirror_skills_to_sandbox(&skills_dir, sandbox.path()).expect("mirror skills");
    let registry = ScriptSkillsRegistry::mock(sandbox.path().to_path_buf());
    registry.reload_all().await.expect("reload skills registry");

    let manifests = collect_manifest_names(&root);
    let records = evaluate_skill_records(&skills_dir, &skill_dirs, &registry, &manifests);
    let (bm25_ok, _) = evaluate_skill_bm25_probes(&skills_dir);
    let (p1_ok, p2_blocked) = run_plane_dispatch_checks(sandbox.path()).await;
    let scorecard = finalize_skills_scorecard(&root, records, bm25_ok, p1_ok, p2_blocked);

    assert!(scorecard.total_skill_dirs >= 65);
    assert_eq!(scorecard.failed_count, 0, "All workspace skills must load");
    assert!(scorecard.plane1_dispatch_ok, "Plane 1 dispatch must work");
    assert!(
        scorecard.plane2_blocked_zero_calls,
        "FR-11 must block Plane 2"
    );
    if std::env::var("SKILLS_STRICT").as_deref() == Ok("1") {
        assert!(
            scorecard.manifest_collisions.is_empty(),
            "Strict: collisions"
        );
        assert!(
            scorecard.codec_strict_frontmatter,
            "Strict: leading frontmatter"
        );
        assert!(scorecard.bm25_precision_passed, "Strict: BM25 precision");
    }
}
