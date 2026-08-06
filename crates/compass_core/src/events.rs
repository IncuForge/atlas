use pi_rpc::{Event, Incoming};
use serde_json::{Map, Value};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AssistantDeltaKind {
    Text,
    Thinking,
    ToolCall,
}

#[derive(Clone, Debug, PartialEq)]
pub enum CompassEvent {
    CommandResponse(pi_rpc::Response),
    AgentStarted,
    AgentSettled,
    AssistantDelta {
        kind: AssistantDeltaKind,
        content_index: Option<u64>,
        delta: String,
    },
    MessageStarted(Value),
    MessageFinished(Value),
    ToolStarted {
        call_id: String,
        name: String,
        arguments: Value,
    },
    ToolUpdated {
        call_id: String,
        name: String,
        partial_result: Value,
    },
    ToolFinished {
        call_id: String,
        name: String,
        result: Value,
        is_error: bool,
    },
    QueueChanged {
        steering: Vec<String>,
        follow_up: Vec<String>,
    },
    CompactionStarted,
    CompactionFinished,
    /// Pi scheduled a retry after a transient compaction or branch-summary error.
    SummarizationRetryScheduled {
        attempt: Option<u64>,
        max_attempts: Option<u64>,
        error_message: Option<String>,
    },
    /// A scheduled summarization retry started. `source` is `compaction` or `branchSummary`.
    SummarizationRetryAttemptStarted {
        source: Option<String>,
    },
    /// Pi's summarization retry loop completed, successfully or otherwise.
    SummarizationRetryFinished,
    ExtensionUiRequest(pi_rpc::ExtensionUiRequest),
    Unknown {
        kind: String,
        fields: Map<String, Value>,
    },
}

pub fn normalize_incoming(incoming: Incoming) -> CompassEvent {
    match incoming {
        Incoming::Response(response) => CompassEvent::CommandResponse(response),
        Incoming::ExtensionUiRequest(request) => CompassEvent::ExtensionUiRequest(request),
        Incoming::Event(event) => normalize_event(event),
    }
}

fn normalize_event(mut event: Event) -> CompassEvent {
    match event.kind.as_str() {
        "agent_start" => CompassEvent::AgentStarted,
        "agent_settled" => CompassEvent::AgentSettled,
        "message_start" => message_event(event, true),
        "message_end" => message_event(event, false),
        "message_update" => normalize_message_update(event),
        "tool_execution_start" => normalize_tool_start(event),
        "tool_execution_update" => normalize_tool_update(event),
        "tool_execution_end" => normalize_tool_end(event),
        "queue_update" => normalize_queue_update(event),
        "compaction_start" => CompassEvent::CompactionStarted,
        "compaction_end" => CompassEvent::CompactionFinished,
        "summarization_retry_scheduled" => normalize_summarization_retry_scheduled(event),
        "summarization_retry_attempt_start" => CompassEvent::SummarizationRetryAttemptStarted {
            source: take_string(&mut event.fields, "source"),
        },
        "summarization_retry_finished" => CompassEvent::SummarizationRetryFinished,
        _ => unknown(event),
    }
}

fn message_event(mut event: Event, started: bool) -> CompassEvent {
    let Some(message) = event.fields.remove("message") else {
        return unknown(event);
    };
    if started {
        CompassEvent::MessageStarted(message)
    } else {
        CompassEvent::MessageFinished(message)
    }
}

fn normalize_message_update(mut event: Event) -> CompassEvent {
    let Some(Value::Object(mut delta_event)) = event.fields.remove("assistantMessageEvent") else {
        return unknown(event);
    };
    let delta_type = take_string(&mut delta_event, "type");
    let kind = match delta_type.as_deref() {
        Some("text_delta") => AssistantDeltaKind::Text,
        Some("thinking_delta") => AssistantDeltaKind::Thinking,
        Some("toolcall_delta") => AssistantDeltaKind::ToolCall,
        _ => return unknown(event),
    };
    let Some(delta) = take_string(&mut delta_event, "delta") else {
        return unknown(event);
    };
    let content_index = delta_event
        .remove("contentIndex")
        .and_then(|value| value.as_u64());
    CompassEvent::AssistantDelta {
        kind,
        content_index,
        delta,
    }
}

fn normalize_tool_start(mut event: Event) -> CompassEvent {
    let Some((call_id, name)) = take_tool_identity(&mut event.fields) else {
        return unknown(event);
    };
    CompassEvent::ToolStarted {
        call_id,
        name,
        arguments: event.fields.remove("args").unwrap_or(Value::Null),
    }
}

fn normalize_tool_update(mut event: Event) -> CompassEvent {
    let Some((call_id, name)) = take_tool_identity(&mut event.fields) else {
        return unknown(event);
    };
    CompassEvent::ToolUpdated {
        call_id,
        name,
        partial_result: event.fields.remove("partialResult").unwrap_or(Value::Null),
    }
}

fn normalize_tool_end(mut event: Event) -> CompassEvent {
    let Some((call_id, name)) = take_tool_identity(&mut event.fields) else {
        return unknown(event);
    };
    CompassEvent::ToolFinished {
        call_id,
        name,
        result: event.fields.remove("result").unwrap_or(Value::Null),
        is_error: event
            .fields
            .remove("isError")
            .and_then(|value| value.as_bool())
            .unwrap_or(false),
    }
}

fn normalize_queue_update(mut event: Event) -> CompassEvent {
    let steering = take_string_array(&mut event.fields, "steering");
    let follow_up = take_string_array(&mut event.fields, "followUp");
    CompassEvent::QueueChanged {
        steering,
        follow_up,
    }
}

fn normalize_summarization_retry_scheduled(mut event: Event) -> CompassEvent {
    CompassEvent::SummarizationRetryScheduled {
        attempt: take_u64(&mut event.fields, "attempt"),
        max_attempts: take_u64(&mut event.fields, "maxAttempts"),
        error_message: take_string(&mut event.fields, "errorMessage"),
    }
}

fn take_tool_identity(fields: &mut Map<String, Value>) -> Option<(String, String)> {
    Some((
        take_string(fields, "toolCallId")?,
        take_string(fields, "toolName")?,
    ))
}

fn take_string(fields: &mut Map<String, Value>, key: &str) -> Option<String> {
    fields.remove(key)?.as_str().map(ToOwned::to_owned)
}

fn take_u64(fields: &mut Map<String, Value>, key: &str) -> Option<u64> {
    fields.remove(key)?.as_u64()
}

fn take_string_array(fields: &mut Map<String, Value>, key: &str) -> Vec<String> {
    fields
        .remove(key)
        .and_then(|value| value.as_array().cloned())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|value| value.as_str().map(ToOwned::to_owned))
        .collect()
}

fn unknown(event: Event) -> CompassEvent {
    CompassEvent::Unknown {
        kind: event.kind,
        fields: event.fields,
    }
}

#[cfg(test)]
#[path = "events_tests.rs"]
mod tests;
