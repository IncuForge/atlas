use serde_json::json;

use super::{decode_available_models, decode_rpc_state, decode_session_stats};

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
