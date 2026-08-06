use compass_core::{AssistantDeltaKind, CompassEvent};
use serde_json::json;

use super::{
    assistant_error, assistant_text, load_model_sets, load_session_bindings,
    parse_pi_package_catalog, resumable_session_file, save_model_sets, save_session_bindings,
    CompassModelSet, CompassModelSetsFile, CompassScopedModel, CompassSessionBinding,
    CompassSessionState, CompassSessionStatus, MAX_RETAINED_TOOLS,
};

#[test]
fn tool_records_stay_bounded_and_keep_the_most_recent_calls() {
    let mut state = CompassSessionState::default();
    let total = MAX_RETAINED_TOOLS + 50;
    for index in 0..total {
        state.apply(&CompassEvent::ToolStarted {
            call_id: format!("call-{index}"),
            name: "bash".to_owned(),
            arguments: json!({ "command": "pwd" }),
        });
        state.apply(&CompassEvent::ToolFinished {
            call_id: format!("call-{index}"),
            name: "bash".to_owned(),
            result: json!({ "content": "x".repeat(1024) }),
            is_error: false,
        });
    }

    assert_eq!(state.tools.len(), MAX_RETAINED_TOOLS);
    // The oldest calls are evicted and the newest are retained.
    assert!(!state.tools.contains_key("call-0"));
    assert!(state.tools.contains_key(&format!("call-{}", total - 1)));
}

#[test]
fn a_result_for_an_evicted_call_does_not_grow_the_map_past_the_cap() {
    let mut state = CompassSessionState::default();
    for index in 0..MAX_RETAINED_TOOLS + 10 {
        state.apply(&CompassEvent::ToolStarted {
            call_id: format!("call-{index}"),
            name: "bash".to_owned(),
            arguments: json!({}),
        });
    }
    // Pi reports a result for a call that has already been evicted.
    state.apply(&CompassEvent::ToolFinished {
        call_id: "call-0".to_owned(),
        name: "bash".to_owned(),
        result: json!({ "content": "late" }),
        is_error: false,
    });

    assert_eq!(state.tools.len(), MAX_RETAINED_TOOLS);
}

#[test]
fn compaction_finishing_clears_the_indicator_and_any_pending_retry() {
    let mut state = CompassSessionState::default();
    state.apply(&CompassEvent::CompactionStarted);
    state.apply(&CompassEvent::SummarizationRetryScheduled {
        attempt: Some(2),
        max_attempts: Some(3),
        error_message: Some("529 overloaded_error".to_owned()),
    });
    assert!(state.is_compacting);
    let retry = state
        .summarization_retry
        .as_ref()
        .expect("a scheduled retry is reported");
    assert_eq!(retry.describe(), "Retrying summarization (2/3): 529 overloaded_error");

    // Pi emits `compaction_end` even when compaction fails, but a Pi process that dies
    // mid-compaction never sends it.
    state.apply(&CompassEvent::CompactionFinished);
    assert!(!state.is_compacting);
    assert!(state.summarization_retry.is_none());
}

#[test]
fn a_summarization_retry_loop_clears_when_it_finishes() {
    let mut state = CompassSessionState::default();
    state.apply(&CompassEvent::CompactionStarted);
    state.apply(&CompassEvent::SummarizationRetryScheduled {
        attempt: Some(1),
        max_attempts: Some(3),
        error_message: None,
    });
    state.apply(&CompassEvent::SummarizationRetryAttemptStarted {
        source: Some("compaction".to_owned()),
    });
    assert!(state.summarization_retry.is_some());

    state.apply(&CompassEvent::SummarizationRetryFinished);
    assert!(state.summarization_retry.is_none());
    // The retry loop finishing is not the compaction finishing.
    assert!(state.is_compacting);
}

#[test]
fn session_state_accumulates_text_and_tool_updates() {
    let mut state = CompassSessionState::default();
    state.apply(&CompassEvent::AgentStarted);
    state.apply(&CompassEvent::AssistantDelta {
        kind: AssistantDeltaKind::Text,
        content_index: Some(0),
        delta: "Hello ".to_owned(),
    });
    state.apply(&CompassEvent::AssistantDelta {
        kind: AssistantDeltaKind::Text,
        content_index: Some(0),
        delta: "Atlas".to_owned(),
    });
    state.apply(&CompassEvent::ToolStarted {
        call_id: "call-1".to_owned(),
        name: "bash".to_owned(),
        arguments: json!({"command": "pwd"}),
    });
    state.apply(&CompassEvent::ToolFinished {
        call_id: "call-1".to_owned(),
        name: "bash".to_owned(),
        result: json!({"content": [{"type": "text", "text": "/tmp"}]}),
        is_error: false,
    });
    state.apply(&CompassEvent::AgentSettled);

    assert_eq!(state.status, CompassSessionStatus::Settled);
    assert_eq!(state.assistant_text, "Hello Atlas");
    assert_eq!(
        state.tools["call-1"].result,
        Some(json!({
            "content": [{"type": "text", "text": "/tmp"}]
        }))
    );
}

#[test]
fn reads_pi_terminal_assistant_text_and_errors() {
    assert_eq!(
        assistant_text(&json!({
            "role": "assistant",
            "content": [{"type": "text", "text": "Hello"}, {"type": "text", "text": " Atlas"}]
        })),
        Some("Hello Atlas".to_owned())
    );
    assert_eq!(
        assistant_error(&json!({
            "role": "assistant",
            "content": [],
            "errorMessage": "401: invalid API key"
        })),
        Some("401: invalid API key".to_owned())
    );
}

#[test]
fn parses_pi_package_cards_in_site_order() {
    let html = r#"
        <span class="packages-count">1-2 / 5306</span>
        <article data-package-card="true" data-package-name="@demo/first" data-package-types="extension">
          <p class="packages-desc">Search &amp; read</p>
          <div class="packages-meta"><span>alice</span><span>200.3K/mo</span><span>2d ago</span></div>
        </article>
        <article data-package-card="true" data-package-name="second" data-package-types="skill">
          <p class="packages-desc">A &lt;useful&gt; skill</p>
          <div class="packages-meta"><span>bob</span><span>8,512/mo</span><span>1mo ago</span></div>
        </article>
    "#;

    let (packages, total) = parse_pi_package_catalog(html).expect("package catalog");

    assert_eq!(total, Some(5306));
    assert_eq!(packages[0].name, "@demo/first");
    assert_eq!(packages[0].description, "Search & read");
    assert_eq!(packages[1].name, "second");
    assert_eq!(packages[1].description, "A <useful> skill");
}

#[test]
fn compass_session_bindings_roundtrip() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let path = directory.path().join("bindings.json");
    let binding = CompassSessionBinding {
        session_file: directory.path().join("session.jsonl"),
        session_id: "pi-session-1".to_owned(),
        working_directory: directory.path().join("workspace"),
    };
    let bindings = [("atlas-conversation-1".to_owned(), binding.clone())]
        .into_iter()
        .collect();

    save_session_bindings(&path, &bindings);

    assert_eq!(
        load_session_bindings(&path).get("atlas-conversation-1"),
        Some(&binding)
    );
}

#[test]
fn model_sets_roundtrip_and_emit_pi_scope_patterns() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let path = directory.path().join("model-sets.json");
    let model_sets = CompassModelSetsFile {
        active_id: Some("review".to_owned()),
        sets: vec![CompassModelSet {
            id: "review".to_owned(),
            name: "Deep review".to_owned(),
            models: vec![CompassScopedModel {
                provider: "anthropic".to_owned(),
                model_id: "claude-opus".to_owned(),
                thinking_level: Some("high".to_owned()),
            }],
        }],
    };

    save_model_sets(&path, &model_sets);

    let restored = load_model_sets(&path);
    assert_eq!(restored, model_sets);
    assert_eq!(
        restored.sets[0].models[0].pattern(),
        "anthropic/claude-opus:high"
    );
}

#[test]
fn compass_only_resumes_an_existing_session_from_the_same_workspace() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let workspace = directory.path().join("workspace");
    let other_workspace = directory.path().join("other");
    let session_file = directory.path().join("session.jsonl");
    std::fs::write(&session_file, "{}\n").expect("session fixture");
    let binding = CompassSessionBinding {
        session_file: session_file.clone(),
        session_id: "pi-session-1".to_owned(),
        working_directory: workspace.clone(),
    };

    assert_eq!(
        resumable_session_file(Some(&binding), &workspace),
        Some(session_file.clone())
    );
    assert_eq!(
        resumable_session_file(Some(&binding), &other_workspace),
        None
    );
    std::fs::remove_file(session_file).expect("remove session fixture");
    assert_eq!(resumable_session_file(Some(&binding), &workspace), None);
}
