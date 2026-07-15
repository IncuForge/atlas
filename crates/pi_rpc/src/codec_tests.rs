use serde_json::json;

use super::{DecodeError, JsonlDecoder, decode_record};
use crate::protocol::Incoming;

#[test]
fn decodes_response_and_preserves_data() {
    let message = decode_record(
        br#"{"id":"r1","type":"response","command":"get_state","success":true,"data":{"isStreaming":false}}"#,
    )
    .unwrap();

    let Incoming::Response(response) = message else {
        panic!("expected response");
    };
    assert_eq!(response.id.unwrap().as_str(), "r1");
    assert_eq!(response.command, "get_state");
    assert_eq!(response.data, Some(json!({"isStreaming": false})));
}

#[test]
fn decodes_extension_ui_request_with_unknown_fields() {
    let message = decode_record(
        br#"{"type":"extension_ui_request","id":"dialog-1","method":"select","title":"Choose","options":["A","B"],"futureField":42}"#,
    )
    .unwrap();

    let Incoming::ExtensionUiRequest(request) = message else {
        panic!("expected extension UI request");
    };
    assert_eq!(request.id, "dialog-1");
    assert_eq!(request.method, "select");
    assert_eq!(request.fields["futureField"], 42);
}

#[test]
fn unknown_event_kind_and_fields_are_preserved() {
    let message = decode_record(br#"{"type":"future_event","value":7}"#).unwrap();
    let Incoming::Event(event) = message else {
        panic!("expected event");
    };
    assert_eq!(event.kind, "future_event");
    assert_eq!(event.fields["value"], 7);
}

#[test]
fn decoder_uses_lf_only_and_accepts_crlf_input() {
    let mut decoder = JsonlDecoder::default();
    let first = decoder.push(b"{\"type\":\"message_update\",\"text\":\"");
    assert!(first.is_empty());

    // U+2028 is a valid JSON string character and must not split an RPC record.
    let second = decoder.push("before\u{2028}after\"}\r\n".as_bytes());
    assert_eq!(second.len(), 1);
    let Incoming::Event(event) = second.into_iter().next().unwrap().unwrap() else {
        panic!("expected event");
    };
    assert_eq!(event.fields["text"], "before\u{2028}after");
    decoder.finish().unwrap();
}

#[test]
fn decoder_reports_unterminated_and_oversized_records() {
    let mut unterminated = JsonlDecoder::default();
    assert!(unterminated.push(b"{\"type\":\"agent_start\"}").is_empty());
    assert!(matches!(
        unterminated.finish(),
        Err(DecodeError::UnterminatedRecord)
    ));

    let mut oversized = JsonlDecoder::new(4);
    let result = oversized.push(b"12345\n");
    assert!(matches!(
        result.as_slice(),
        [Err(DecodeError::RecordTooLarge { max_bytes: 4 })]
    ));
}
