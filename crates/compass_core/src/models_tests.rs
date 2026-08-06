use serde_json::json;

use pi_rpc::ThinkingLevel;

use super::{
    CompassModelInfo, decode_available_models, decode_available_thinking_levels, decode_rpc_state,
    decode_session_stats,
};

#[test]
fn decodes_pi_model_catalog_and_preserves_unknown_fields() {
    let models = decode_available_models(json!({
        "models": [{
            "id": "local-model",
            "name": "Local Model",
            "api": "openai-completions",
            "provider": "lmstudio",
            "baseUrl": "http://localhost:1234/v1",
            "reasoning": false,
            "input": ["text"],
            "contextWindow": 128000,
            "maxTokens": 16384,
            "futureCapability": true
        }]
    }))
    .unwrap();

    assert_eq!(models[0].provider, "lmstudio");
    assert_eq!(models[0].context_window, Some(128000));
    assert_eq!(models[0].extra["futureCapability"], json!(true));
}

#[test]
fn decodes_pi_session_state_with_active_model() {
    let state = decode_rpc_state(json!({
        "model": {
            "id": "model-1",
            "name": "Model 1",
            "api": "anthropic-messages",
            "provider": "anthropic"
        },
        "thinkingLevel": "high",
        "isStreaming": false,
        "isCompacting": false,
        "steeringMode": "all",
        "followUpMode": "all",
        "sessionFile": "/tmp/session.jsonl",
        "sessionId": "session-1",
        "autoCompactionEnabled": true,
        "messageCount": 4,
        "pendingMessageCount": 0
    }))
    .unwrap();

    assert_eq!(state.model.unwrap().id, "model-1");
    assert_eq!(state.thinking_level, "high");
    assert_eq!(state.session_file.as_deref(), Some("/tmp/session.jsonl"));
    assert_eq!(state.extra["steeringMode"], json!("all"));
}

#[test]
fn decodes_pi_context_usage_from_session_stats() {
    let stats = decode_session_stats(json!({
        "sessionId": "session-1",
        "tokens": { "total": 105000 },
        "contextUsage": {
            "tokens": 60000,
            "contextWindow": 200000,
            "percent": 30
        }
    }))
    .unwrap();

    let usage = stats.context_usage.unwrap();
    assert_eq!(usage.tokens, Some(60000));
    assert_eq!(usage.context_window, 200000);
    assert_eq!(usage.percent, Some(30.0));
}

#[test]
fn derives_only_the_thinking_levels_supported_by_pi_model_metadata() {
    let model: CompassModelInfo = serde_json::from_value(json!({
        "id": "reasoner",
        "name": "Reasoner",
        "api": "openai-responses",
        "provider": "example",
        "reasoning": true,
        "thinkingLevelMap": {
            "minimal": null,
            "xhigh": "xhigh",
            "max": null
        }
    }))
    .unwrap();

    assert_eq!(
        model.supported_thinking_levels(),
        vec![
            ThinkingLevel::Off,
            ThinkingLevel::Low,
            ThinkingLevel::Medium,
            ThinkingLevel::High,
            ThinkingLevel::Xhigh,
        ]
    );
}

#[test]
fn hides_thinking_for_non_reasoning_models() {
    let model: CompassModelInfo = serde_json::from_value(json!({
        "id": "plain",
        "name": "Plain",
        "api": "openai-completions",
        "provider": "example",
        "reasoning": false
    }))
    .unwrap();

    assert!(model.supported_thinking_levels().is_empty());
}

#[test]
fn exposes_lm_studio_reasoning_as_an_on_off_control() {
    let model: CompassModelInfo = serde_json::from_value(json!({
        "id": "local-reasoner",
        "name": "Local Reasoner",
        "api": "openai-completions",
        "provider": "lmstudio",
        "reasoning": true
    }))
    .unwrap();

    assert_eq!(
        model.supported_thinking_levels(),
        vec![ThinkingLevel::Off, ThinkingLevel::High]
    );
    assert_eq!(
        model.clamp_thinking_level(ThinkingLevel::Medium),
        Some(ThinkingLevel::High)
    );
}

#[test]
fn decodes_pi_authoritative_thinking_levels() {
    let levels = decode_available_thinking_levels(json!({
        "levels": ["off", "minimal", "low", "medium", "high"]
    }))
    .unwrap();

    assert_eq!(
        levels,
        vec![
            ThinkingLevel::Off,
            ThinkingLevel::Minimal,
            ThinkingLevel::Low,
            ThinkingLevel::Medium,
            ThinkingLevel::High,
        ]
    );
}

#[test]
fn a_model_without_reasoning_reports_only_off() {
    let levels = decode_available_thinking_levels(json!({ "levels": ["off"] })).unwrap();

    assert_eq!(levels, vec![ThinkingLevel::Off]);
}

#[test]
fn a_thinking_level_added_by_a_newer_pi_is_skipped_rather_than_failing() {
    let levels =
        decode_available_thinking_levels(json!({ "levels": ["off", "ludicrous", "high"] })).unwrap();

    assert_eq!(levels, vec![ThinkingLevel::Off, ThinkingLevel::High]);
}
