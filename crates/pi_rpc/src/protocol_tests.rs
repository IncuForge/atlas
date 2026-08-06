use serde_json::json;

use super::{
    Command, ImageContent, QueueMode, RequestId, StreamingBehavior, ThinkingLevel, encode_command,
};

#[test]
fn prompt_serializes_to_pi_wire_shape() {
    let command = Command::Prompt {
        id: Some(RequestId::new("request-1")),
        message: "What is in this image?".to_owned(),
        images: vec![ImageContent::new("aGVsbG8=", "image/png")],
        streaming_behavior: Some(StreamingBehavior::FollowUp),
    };

    let bytes = encode_command(&command).unwrap();
    assert_eq!(bytes.last(), Some(&b'\n'));
    let payload = serde_json::from_slice::<serde_json::Value>(&bytes[..bytes.len() - 1]).unwrap();
    assert!(payload.get("system").is_none());
    assert_eq!(
        payload,
        json!({
            "type": "prompt",
            "id": "request-1",
            "message": "What is in this image?",
            "images": [{"type": "image", "data": "aGVsbG8=", "mimeType": "image/png"}],
            "streamingBehavior": "followUp"
        })
    );
}

#[test]
fn model_and_thinking_commands_use_documented_field_names() {
    let model = Command::SetModel {
        id: None,
        provider: "anthropic".to_owned(),
        model_id: "claude-sonnet".to_owned(),
    };
    let thinking = Command::SetThinkingLevel {
        id: None,
        level: ThinkingLevel::Xhigh,
    };

    assert_eq!(
        serde_json::to_value(model).unwrap(),
        json!({"type": "set_model", "provider": "anthropic", "modelId": "claude-sonnet"})
    );
    assert_eq!(
        serde_json::to_value(thinking).unwrap(),
        json!({"type": "set_thinking_level", "level": "xhigh"})
    );
    assert_eq!(
        serde_json::to_value(Command::GetAvailableThinkingLevels { id: None }).unwrap(),
        json!({"type": "get_available_thinking_levels"})
    );
}

#[test]
fn session_and_queue_commands_use_documented_field_names() {
    assert_eq!(
        serde_json::to_value(Command::SetFollowUpMode {
            id: None,
            mode: QueueMode::OneAtATime,
        })
        .unwrap(),
        json!({"type": "set_follow_up_mode", "mode": "one-at-a-time"})
    );
    assert_eq!(
        serde_json::to_value(Command::SwitchSession {
            id: None,
            session_path: "/tmp/session.jsonl".to_owned(),
        })
        .unwrap(),
        json!({"type": "switch_session", "sessionPath": "/tmp/session.jsonl"})
    );
    assert_eq!(
        serde_json::to_value(Command::ExportHtml {
            id: None,
            output_path: Some("/tmp/session.html".to_owned()),
        })
        .unwrap(),
        json!({"type": "export_html", "outputPath": "/tmp/session.html"})
    );
}
