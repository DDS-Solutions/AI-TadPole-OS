//! @docs ARCHITECTURE:Agent
//!
//! ### AI Context Alignment
//! - **Subsystem**: Sovereign Engine / Agent Runner / tests_directives_sandbox
//!
//! ### AI Assist Note
//! - Tier 2 sandboxed directive verification using ephemeral tempdirs, mock SQLite,
//!   and an in-process Axum OpenAI mock server. Never calls live cloud LLMs or mutates `directives/`.
//!
//! ### 🔍 Debugging & Observability
//! - **Local Errors**: none
//! - **Telemetry Targets**: none declared

use super::persistence::save_agent_db;
use super::runner::{AgentRunner, PLANE2_DEPARTMENT_MARKER};
use super::script_skills::ScriptSkillsRegistry;
use super::types::{EngineAgent, ExecutionMode, ModelConfig, ModelProvider, TaskPayload};
use super::workflows::load_workflow;
use crate::error::AppError;
use crate::services::bm25_memory::Bm25MemoryEngine;
use crate::state::AppState;
use axum::{extract::State, routing::post, Json, Router};
use parking_lot::Mutex;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tempfile::tempdir;

const GOVERNANCE_DOCS: &[&str] = &[
    "IDENTITY.md",
    "LONG_TERM_MEMORY.md",
    "FAULT_REGISTRY.md",
    "GEMINI.md",
    "documentation_policy.md",
];

#[derive(Default)]
struct MockLlmRecorder {
    prompts: Mutex<Vec<String>>,
}

impl MockLlmRecorder {
    fn reset(&self) {
        self.prompts.lock().clear();
    }

    fn record(&self, prompt: String) -> usize {
        let mut guard = self.prompts.lock();
        guard.push(prompt);
        guard.len()
    }

    fn snapshot(&self) -> Vec<String> {
        self.prompts.lock().clone()
    }
}

#[derive(Serialize)]
struct DirectiveReplayRecord {
    path: String,
    stem: String,
    top_level: bool,
    governance_doc: bool,
    exposed_in_skills_registry: bool,
    load_ok: bool,
    load_error: Option<String>,
    step_count: usize,
    replay_ok: bool,
    replay_error: Option<String>,
    llm_calls: usize,
    max_prompt_chars: usize,
    total_prompt_chars: usize,
    sample_step_titles: Vec<String>,
}

#[derive(Serialize)]
struct Tier2Scorecard {
    schema_version: u32,
    tier: &'static str,
    total_files: usize,
    top_level_files: usize,
    feature_files: usize,
    load_ok_count: usize,
    load_failed_count: usize,
    replay_ok_count: usize,
    replay_failed_count: usize,
    governance_registry_leaks: Vec<String>,
    max_step_count: usize,
    max_prompt_chars_observed: usize,
    bm25_precision_passed: bool,
    records: Vec<DirectiveReplayRecord>,
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn extract_prompt_text(body: &serde_json::Value) -> String {
    let Some(msgs) = body.get("messages").and_then(|m| m.as_array()) else {
        return String::new();
    };
    msgs.iter()
        .filter_map(|m| m.get("content").and_then(|c| c.as_str()))
        .collect::<Vec<_>>()
        .join("\n")
}

async fn handle_mock_completion(
    State(rec): State<Arc<MockLlmRecorder>>,
    Json(body): Json<serde_json::Value>,
) -> Json<serde_json::Value> {
    let step_num = rec.record(extract_prompt_text(&body));
    Json(serde_json::json!({
        "choices": [{
            "message": {
                "role": "assistant",
                "content": format!("Sandbox mock receipt for step {step_num}.")
            },
            "finish_reason": "stop"
        }],
        "usage": {"prompt_tokens": 12, "completion_tokens": 8, "total_tokens": 20}
    }))
}

async fn spawn_mock_openai_server() -> (String, Arc<MockLlmRecorder>, tokio::task::JoinHandle<()>) {
    let recorder = Arc::new(MockLlmRecorder::default());
    let app = Router::new()
        .route("/v1/chat/completions", post(handle_mock_completion))
        .with_state(Arc::clone(&recorder));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind loopback mock server");
    let addr = listener.local_addr().expect("read mock server addr");
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://{addr}/v1"), recorder, handle)
}

fn build_sandbox_agent(id: &str, department: &str, workflow: &str, base_url: &str) -> EngineAgent {
    let mut agent = EngineAgent::default();
    agent.identity.id = id.to_string();
    agent.identity.name = format!("Sandbox {id}");
    agent.identity.department = department.to_string();
    agent.economics.budget_usd = 10.0;
    agent.capabilities.workflows = vec![workflow.to_string()];
    agent.models.model = ModelConfig {
        provider: ModelProvider::Openai,
        model_id: "gpt-4o-mini".to_string(),
        api_key: Some("sandbox-test-key".to_string()),
        base_url: Some(base_url.to_string()),
        reasoning_depth: Some(1),
        input_cost_per_m: Some(0.0),
        output_cost_per_m: Some(0.0),
        ..Default::default()
    };
    agent
}

fn build_workflow_payload(workflow: &str, base_url: &str) -> TaskPayload {
    TaskPayload {
        message: format!("/{workflow} execute sandbox replay"),
        primary_goal: Some(format!("Sandbox replay of directive {workflow}")),
        provider: Some(ModelProvider::Openai),
        model_id: Some("gpt-4o-mini".to_string()),
        api_key: Some("sandbox-test-key".to_string()),
        base_url: Some(base_url.to_string()),
        safe_mode: Some(true),
        execution_mode: Some(ExecutionMode::Chat),
        skip_socratic_gate: Some(true),
        ..Default::default()
    }
}

fn copy_directives_into_sandbox(src_directives: &Path, dst_root: &Path) -> std::io::Result<()> {
    let dst_directives = dst_root.join("directives");
    std::fs::create_dir_all(&dst_directives)?;
    for entry in walkdir::WalkDir::new(src_directives).into_iter().flatten() {
        let path = entry.path();
        let is_md = path.is_file() && path.extension().and_then(|e| e.to_str()) == Some("md");
        if !is_md {
            continue;
        }
        let rel = path.strip_prefix(src_directives).expect("strip prefix");
        let dest = dst_directives.join(rel);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(path, dest)?;
    }
    Ok(())
}

fn collect_directive_files(directives_dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = walkdir::WalkDir::new(directives_dir)
        .into_iter()
        .flatten()
        .map(|e| e.into_path())
        .filter(|p| p.is_file() && p.extension().and_then(|e| e.to_str()) == Some("md"))
        .collect();
    files.sort();
    files
}

fn evaluate_bm25_probes(directives_dir: &Path) -> (bool, Vec<(String, Vec<String>)>) {
    let engine = Bm25MemoryEngine::new(vec![directives_dir.to_path_buf()]);
    let probes = [
        ("FR-11 Permission Firewall Dual-Plane", "IDENTITY.md"),
        ("Gap-Finding Phase Socratic Gate", "orchestrate.md"),
        ("Merkle Audit Trail BudgetGuard", "security_audit.md"),
        ("Emergency Shutdown Kill Switch", "emergency_shutdown.md"),
    ];
    let mut all_ok = true;
    let mut details = Vec::new();
    for (query, expected_file) in probes {
        let hits = engine.search(query, 5);
        let top_paths: Vec<String> = hits.iter().map(|h| h.relative_path.clone()).collect();
        if !top_paths.iter().take(3).any(|p| p.ends_with(expected_file)) {
            all_ok = false;
        }
        details.push((format!("{query} -> {expected_file}"), top_paths));
    }
    (all_ok, details)
}

struct SandboxHarness<'a> {
    root: &'a Path,
    sandbox_root: &'a Path,
    registry: &'a ScriptSkillsRegistry,
    runner: &'a AgentRunner,
    state: &'a AppState,
    recorder: &'a MockLlmRecorder,
    base_url: &'a str,
}

impl<'a> SandboxHarness<'a> {
    async fn replay_stem(&self, stem: &str) -> (bool, Option<String>, usize, usize, usize) {
        let agent_id = format!("sandbox-replay-{}", uuid::Uuid::new_v4().simple());
        let mut agent = build_sandbox_agent(
            &agent_id,
            "Plane 1: Engine-Maintenance",
            stem,
            self.base_url,
        );
        if let Err(err) = save_agent_db(&self.state.resources.pool, &mut agent).await {
            return (false, Some(format!("save_agent_db: {err}")), 0, 0, 0);
        }
        self.state.registry.agents.insert(agent_id.clone(), agent);
        self.recorder.reset();

        let payload = build_workflow_payload(stem, self.base_url);
        let outcome = self.runner.run_with_output(agent_id, payload).await;
        let prompts = self.recorder.snapshot();
        let max_chars = prompts.iter().map(String::len).max().unwrap_or(0);
        let total_chars: usize = prompts.iter().map(String::len).sum();
        match outcome {
            Ok(_) => (true, None, prompts.len(), max_chars, total_chars),
            Err(err) => (
                false,
                Some(err.to_string()),
                prompts.len(),
                max_chars,
                total_chars,
            ),
        }
    }

    fn base_record(&self, path: &Path) -> DirectiveReplayRecord {
        let directives_dir = self.root.join("directives");
        let rel = path
            .strip_prefix(self.root)
            .expect("relative path")
            .to_string_lossy()
            .replace('\\', "/");
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let fname = path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        DirectiveReplayRecord {
            path: rel,
            top_level: path.parent() == Some(directives_dir.as_path()),
            governance_doc: GOVERNANCE_DOCS.contains(&fname.as_str()),
            exposed_in_skills_registry: self.registry.workflows.contains_key(&stem),
            stem,
            load_ok: false,
            load_error: None,
            step_count: 0,
            replay_ok: false,
            replay_error: None,
            llm_calls: 0,
            max_prompt_chars: 0,
            total_prompt_chars: 0,
            sample_step_titles: Vec::new(),
        }
    }

    async fn evaluate_directive(&self, path: &Path) -> DirectiveReplayRecord {
        let mut rec = self.base_record(path);
        if !rec.top_level || rec.governance_doc {
            return rec;
        }
        let wf = match load_workflow(self.sandbox_root, &rec.stem).await {
            Ok(wf) => wf,
            Err(err) => {
                rec.load_error = Some(err.to_string());
                return rec;
            }
        };
        rec.load_ok = true;
        rec.step_count = wf.steps.len();
        rec.sample_step_titles = wf.steps.iter().take(5).map(|s| s.title.clone()).collect();
        let (ok, err, calls, max_c, tot_c) = self.replay_stem(&rec.stem).await;
        rec.replay_ok = ok;
        rec.replay_error = err;
        rec.llm_calls = calls;
        rec.max_prompt_chars = max_c;
        rec.total_prompt_chars = tot_c;
        rec
    }
}

fn build_scorecard(records: Vec<DirectiveReplayRecord>, bm25_ok: bool) -> Tier2Scorecard {
    let gov_leaks = records
        .iter()
        .filter(|r| r.governance_doc && r.exposed_in_skills_registry)
        .map(|r| r.path.clone())
        .collect();
    Tier2Scorecard {
        schema_version: 1,
        tier: "tier2_sandbox_mock_llm_replay",
        total_files: records.len(),
        top_level_files: records.iter().filter(|r| r.top_level).count(),
        feature_files: records.iter().filter(|r| !r.top_level).count(),
        load_ok_count: records.iter().filter(|r| r.load_ok).count(),
        load_failed_count: records
            .iter()
            .filter(|r| r.top_level && !r.governance_doc && !r.load_ok)
            .count(),
        replay_ok_count: records.iter().filter(|r| r.replay_ok).count(),
        replay_failed_count: records.iter().filter(|r| r.load_ok && !r.replay_ok).count(),
        governance_registry_leaks: gov_leaks,
        max_step_count: records.iter().map(|r| r.step_count).max().unwrap_or(0),
        max_prompt_chars_observed: records
            .iter()
            .map(|r| r.max_prompt_chars)
            .max()
            .unwrap_or(0),
        bm25_precision_passed: bm25_ok,
        records,
    }
}

fn write_and_report_scorecard(root: &Path, scorecard: &Tier2Scorecard) {
    let report_path = root.join(".tmp").join("directives_tier2_report.json");
    let _ = std::fs::create_dir_all(root.join(".tmp"));
    std::fs::write(
        &report_path,
        serde_json::to_string_pretty(scorecard).expect("serialize scorecard"),
    )
    .expect("write tier2 scorecard");
    println!(
        "[Tier2] Directives={} (top_level={}, features={}) | load_ok={} load_fail={} | replay_ok={} replay_fail={} | gov_leaks={} | max_steps={} | max_prompt_chars={} | bm25_ok={}",
        scorecard.total_files,
        scorecard.top_level_files,
        scorecard.feature_files,
        scorecard.load_ok_count,
        scorecard.load_failed_count,
        scorecard.replay_ok_count,
        scorecard.replay_failed_count,
        scorecard.governance_registry_leaks.len(),
        scorecard.max_step_count,
        scorecard.max_prompt_chars_observed,
        scorecard.bm25_precision_passed
    );
    println!("[Tier2] Report written to {}", report_path.display());
}

async fn setup_orchestrate_sandbox(
    agent_id: &str,
    department: &str,
) -> (
    tempfile::TempDir,
    String,
    Arc<MockLlmRecorder>,
    tokio::task::JoinHandle<()>,
    AgentRunner,
) {
    let temp = tempdir().expect("create sandbox tempdir");
    std::fs::create_dir_all(temp.path().join("directives")).expect("create directives dir");
    std::fs::copy(
        repo_root().join("directives/orchestrate.md"),
        temp.path().join("directives/orchestrate.md"),
    )
    .expect("copy orchestrate.md");

    let (base_url, recorder, server) = spawn_mock_openai_server().await;
    let mut mock_state = AppState::new_minimal_mock().await;
    mock_state.base_dir = temp.path().to_path_buf();
    let state = Arc::new(mock_state);
    let mut agent = build_sandbox_agent(agent_id, department, "orchestrate", &base_url);
    save_agent_db(&state.resources.pool, &mut agent)
        .await
        .expect("save sandbox agent");
    state
        .registry
        .agents
        .insert(agent.identity.id.clone(), agent);
    (temp, base_url, recorder, server, AgentRunner::new(state))
}

#[tokio::test]
async fn test_tier2_sandbox_replay_canonical_orchestrate_workflow() {
    let (_temp, base_url, recorder, server, runner) =
        setup_orchestrate_sandbox("sandbox-orchestrate", "Plane 1: Engine-Maintenance").await;
    let result = runner
        .run_with_output(
            "sandbox-orchestrate".to_string(),
            build_workflow_payload("orchestrate", &base_url),
        )
        .await
        .expect("orchestrate workflow must complete in sandbox");

    let prompts = recorder.snapshot();
    assert_eq!(prompts.len(), 8, "orchestrate.md must replay all 8 steps");
    assert!(prompts[0].contains("### GLOBAL MISSION DIRECTIVE:"));
    assert!(prompts[0].contains("### STEP TITLE:"));
    assert!(result.text.contains("## Step:"));
    server.abort();
}

#[tokio::test]
async fn test_tier2_plane2_agent_fails_closed_on_workflow_replay() {
    let (_temp, base_url, recorder, server, runner) =
        setup_orchestrate_sandbox("sandbox-plane2-blocked", PLANE2_DEPARTMENT_MARKER).await;
    let err = runner
        .run_with_output(
            "sandbox-plane2-blocked".to_string(),
            build_workflow_payload("orchestrate", &base_url),
        )
        .await
        .expect_err("Plane 2 agent must fail closed before workflow replay");
    assert!(matches!(err, AppError::Forbidden(_)));
    assert_eq!(
        recorder.snapshot().len(),
        0,
        "FR-11 must block before any LLM call"
    );
    server.abort();
}

#[tokio::test]
async fn test_tier2_bm25_directive_retrieval_precision() {
    let (all_ok, details) = evaluate_bm25_probes(&repo_root().join("directives"));
    let strict = std::env::var("DIRECTIVES_STRICT").as_deref() == Ok("1");
    for (probe, top_paths) in &details {
        println!("[Tier2][BM25] {probe} => {top_paths:?}");
    }
    // Canonical workflow SOPs must already rank in top-3 (currently all hit #1).
    for (probe, top_paths) in details.iter().skip(1) {
        let expected = probe.rsplit(" -> ").next().unwrap_or_default();
        assert!(
            top_paths.iter().take(3).any(|p| p.ends_with(expected)),
            "BM25 regression on canonical probe {probe}: {top_paths:?}"
        );
    }
    if strict {
        assert!(
            all_ok,
            "Strict mode: BM25 top-3 precision failed: {details:?}"
        );
    }
}

fn assert_scorecard_invariants(scorecard: &Tier2Scorecard) {
    assert!(
        scorecard.total_files >= 60,
        "Expected full directives corpus"
    );
    assert!(
        scorecard.replay_ok_count > 0,
        "Expected canonical directives to replay"
    );
    if std::env::var("DIRECTIVES_STRICT").as_deref() != Ok("1") {
        return;
    }
    assert_eq!(
        scorecard.load_failed_count, 0,
        "Strict mode: load failures found"
    );
    assert_eq!(
        scorecard.replay_failed_count, 0,
        "Strict mode: replay failures found"
    );
    assert!(
        scorecard.governance_registry_leaks.is_empty(),
        "Strict mode: governance leaks"
    );
}

#[tokio::test]
async fn test_tier2_live_directives_sandbox_baseline_scorecard() {
    let root = repo_root();
    let directives_dir = root.join("directives");
    let sandbox = tempdir().expect("create sandbox tempdir");
    copy_directives_into_sandbox(&directives_dir, sandbox.path()).expect("mirror directives");

    let registry = ScriptSkillsRegistry::mock(sandbox.path().to_path_buf());
    registry
        .reload_all()
        .await
        .expect("reload sandbox ScriptSkillsRegistry");

    let (base_url, recorder, server) = spawn_mock_openai_server().await;
    let mut mock_state = AppState::new_minimal_mock().await;
    mock_state.base_dir = sandbox.path().to_path_buf();
    let state = Arc::new(mock_state);
    let runner = AgentRunner::new(Arc::clone(&state));
    let harness = SandboxHarness {
        root: &root,
        sandbox_root: sandbox.path(),
        registry: &registry,
        runner: &runner,
        state: &state,
        recorder: &recorder,
        base_url: &base_url,
    };

    let mut records = Vec::new();
    for path in collect_directive_files(&directives_dir) {
        records.push(harness.evaluate_directive(&path).await);
    }
    let (bm25_ok, _) = evaluate_bm25_probes(&directives_dir);
    let scorecard = build_scorecard(records, bm25_ok);
    write_and_report_scorecard(&root, &scorecard);
    assert_scorecard_invariants(&scorecard);
    server.abort();
}
