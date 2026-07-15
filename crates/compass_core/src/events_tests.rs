use pi_rpc::{Incoming, JsonlDecoder};
use serde_json::json;

use super::{AssistantDeltaKind, CompassEvent, normalize_incoming};

fn decode(json: &str) -> Incoming {
    let mut decoder = JsonlDecoder::default();
    let mut input = json.as_bytes().to_vec();
    input.push(b'\n');
    decoder.push(&input).pop().unwrap().unwrap()
}

#[test]
fn normalizes_streaming_text_delta() {
    let event = normalize_incoming(decode(
        r#"{"type":"message_update","message":{},"assistantMessageEvent":{"type":"text_delta","contentIndex":2,"delta":"Hello"}}"#,
    ));

    assert_eq!(
        event,
        CompassEvent::AssistantDelta {
            kind: AssistantDeltaKind::Text,
            content_index: Some(2),
            delta: "Hello".to_owned(),
        }
    );
}

#[test]
fn normalizes_tool_lifecycle_without_losing_payloads() {
    let started = normalize_incoming(decode(
        r#"{"type":"tool_execution_start","toolCallId":"call-1","toolName":"bash","args":{"command":"pwd"}}"#,
    ));
    assert_eq!(
        started,
        CompassEvent::ToolStarted {
            call_id: "call-1".to_owned(),
            name: "bash".to_owned(),
            arguments: json!({"command": "pwd"}),
        }
    );

    let finished = normalize_incoming(decode(
        r#"{"type":"tool_execution_end","toolCallId":"call-1","toolName":"bash","result":{"content":[{"type":"text","text":"ok"}]},"isError":false}"#,
    ));
    assert_eq!(
        finished,
        CompassEvent::ToolFinished {
            call_id: "call-1".to_owned(),
            name: "bash".to_owned(),
            result: json!({"content": [{"type": "text", "text": "ok"}]}),
            is_error: false,
        }
    );
}

#[test]
fn preserves_unknown_events_for_newer_pi_versions() {
    let event = normalize_incoming(decode(
        r#"{"type":"future_event","newField":{"enabled":true}}"#,
    ));

    let CompassEvent::Unknown { kind, fields } = event else {
        panic!("expected unknown event");
    };
    assert_eq!(kind, "future_event");
    assert_eq!(fields["newField"], json!({"enabled": true}));
}
