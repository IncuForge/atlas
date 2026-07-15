use std::sync::Arc;

use async_channel::{Receiver, Sender};
use uuid::Uuid;
use warp_multi_agent_api as api;

use crate::ai::{agent::api::ResponseStream, api_error::AIApiError};

#[derive(Clone, Copy)]
enum MessageKind {
    Reasoning,
    Text,
}

/// 把 Pi 的增量事件投影到现有富对话 UI 使用的 response stream。
/// Pi 自己执行工具，因此这里绝不生成可执行的 Warp ToolCall action。
pub(super) struct CompassResponseBridge {
    sender: Option<Sender<Result<api::ResponseEvent, Arc<AIApiError>>>>,
    task_id: String,
    request_id: String,
    reasoning_message_id: Option<String>,
    text_message_id: Option<String>,
}

pub(crate) struct CompassResponseStart {
    pub conversation_id: String,
    pub root_task_id: String,
    pub target_task_id: String,
    pub needs_create_task: bool,
    pub user_query: String,
}

impl CompassResponseBridge {
    pub fn start(input: CompassResponseStart) -> (Self, ResponseStream) {
        let (sender, receiver) = async_channel::unbounded();
        let request_id = Uuid::new_v4().to_string();
        let bridge = Self {
            sender: Some(sender),
            task_id: input.target_task_id.clone(),
            request_id: request_id.clone(),
            reasoning_message_id: None,
            text_message_id: None,
        };

        bridge.emit(response_init(&request_id, &input.conversation_id));
        if input.needs_create_task {
            bridge.emit(create_task(&input.root_task_id));
        }
        bridge.emit(add_messages(
            &input.target_task_id,
            vec![user_query_message(
                &input.target_task_id,
                &request_id,
                input.user_query,
            )],
        ));

        (bridge, receiver_stream(receiver))
    }

    pub fn append_text(&mut self, delta: String) {
        self.append(MessageKind::Text, delta);
    }

    pub fn append_reasoning(&mut self, delta: String) {
        self.append(MessageKind::Reasoning, delta);
    }

    pub fn finish(&mut self, context_window_usage: Option<f32>) {
        self.emit(finished(context_window_usage));
        self.sender.take();
    }

    pub fn fail(&mut self, message: String) {
        if let Some(sender) = &self.sender {
            let _ = sender.try_send(Err(Arc::new(AIApiError::Other(anyhow::anyhow!(message)))));
        }
        self.sender.take();
    }

    fn append(&mut self, kind: MessageKind, delta: String) {
        let existing_id = match kind {
            MessageKind::Reasoning => self.reasoning_message_id.clone(),
            MessageKind::Text => self.text_message_id.clone(),
        };
        if let Some(message_id) = existing_id {
            self.emit(append_message(&self.task_id, &message_id, kind, delta));
            return;
        }

        let message = agent_message(&self.task_id, &self.request_id, kind, delta);
        let message_id = message.id.clone();
        self.emit(add_messages(&self.task_id, vec![message]));
        match kind {
            MessageKind::Reasoning => self.reasoning_message_id = Some(message_id),
            MessageKind::Text => self.text_message_id = Some(message_id),
        }
    }

    fn emit(&self, event: api::ResponseEvent) {
        if let Some(sender) = &self.sender {
            let _ = sender.try_send(Ok(event));
        }
    }
}

fn receiver_stream(
    receiver: Receiver<Result<api::ResponseEvent, Arc<AIApiError>>>,
) -> ResponseStream {
    Box::pin(receiver)
}

fn response_init(request_id: &str, conversation_id: &str) -> api::ResponseEvent {
    api::ResponseEvent {
        r#type: Some(api::response_event::Type::Init(
            api::response_event::StreamInit {
                request_id: request_id.to_owned(),
                conversation_id: conversation_id.to_owned(),
                run_id: String::new(),
            },
        )),
    }
}

fn create_task(task_id: &str) -> api::ResponseEvent {
    api::ResponseEvent {
        r#type: Some(api::response_event::Type::ClientActions(
            api::response_event::ClientActions {
                actions: vec![api::ClientAction {
                    action: Some(api::client_action::Action::CreateTask(
                        api::client_action::CreateTask {
                            task: Some(api::Task {
                                id: task_id.to_owned(),
                                description: String::new(),
                                dependencies: None,
                                messages: vec![],
                                summary: String::new(),
                                server_data: String::new(),
                            }),
                        },
                    )),
                }],
            },
        )),
    }
}

fn add_messages(task_id: &str, messages: Vec<api::Message>) -> api::ResponseEvent {
    api::ResponseEvent {
        r#type: Some(api::response_event::Type::ClientActions(
            api::response_event::ClientActions {
                actions: vec![api::ClientAction {
                    action: Some(api::client_action::Action::AddMessagesToTask(
                        api::client_action::AddMessagesToTask {
                            task_id: task_id.to_owned(),
                            messages,
                        },
                    )),
                }],
            },
        )),
    }
}

fn user_query_message(task_id: &str, request_id: &str, query: String) -> api::Message {
    api::Message {
        id: Uuid::new_v4().to_string(),
        task_id: task_id.to_owned(),
        server_message_data: String::new(),
        citations: vec![],
        message: Some(api::message::Message::UserQuery(api::message::UserQuery {
            query,
            ..Default::default()
        })),
        request_id: request_id.to_owned(),
        timestamp: None,
    }
}

fn agent_message(
    task_id: &str,
    request_id: &str,
    kind: MessageKind,
    content: String,
) -> api::Message {
    let message = match kind {
        MessageKind::Reasoning => {
            api::message::Message::AgentReasoning(api::message::AgentReasoning {
                reasoning: content,
                finished_duration: None,
            })
        }
        MessageKind::Text => {
            api::message::Message::AgentOutput(api::message::AgentOutput { text: content })
        }
    };
    api::Message {
        id: Uuid::new_v4().to_string(),
        task_id: task_id.to_owned(),
        server_message_data: String::new(),
        citations: vec![],
        message: Some(message),
        request_id: request_id.to_owned(),
        timestamp: None,
    }
}

fn append_message(
    task_id: &str,
    message_id: &str,
    kind: MessageKind,
    content: String,
) -> api::ResponseEvent {
    let (message, mask_path) = match kind {
        MessageKind::Reasoning => (
            api::message::Message::AgentReasoning(api::message::AgentReasoning {
                reasoning: content,
                finished_duration: None,
            }),
            "agent_reasoning.reasoning",
        ),
        MessageKind::Text => (
            api::message::Message::AgentOutput(api::message::AgentOutput { text: content }),
            "agent_output.text",
        ),
    };
    api::ResponseEvent {
        r#type: Some(api::response_event::Type::ClientActions(
            api::response_event::ClientActions {
                actions: vec![api::ClientAction {
                    action: Some(api::client_action::Action::AppendToMessageContent(
                        api::client_action::AppendToMessageContent {
                            task_id: task_id.to_owned(),
                            message: Some(api::Message {
                                id: message_id.to_owned(),
                                task_id: task_id.to_owned(),
                                server_message_data: String::new(),
                                citations: vec![],
                                message: Some(message),
                                request_id: String::new(),
                                timestamp: None,
                            }),
                            mask: Some(prost_types::FieldMask {
                                paths: vec![mask_path.to_owned()],
                            }),
                        },
                    )),
                }],
            },
        )),
    }
}

fn finished(context_window_usage: Option<f32>) -> api::ResponseEvent {
    let conversation_usage_metadata = context_window_usage.map(|usage| {
        api::response_event::stream_finished::ConversationUsageMetadata {
            context_window_usage: usage.clamp(0.0, 1.0),
            summarized: false,
            credits_spent: 0.0,
            #[allow(deprecated)]
            token_usage: Vec::new(),
            tool_usage_metadata: None,
            warp_token_usage: std::collections::HashMap::new(),
            byok_token_usage: std::collections::HashMap::new(),
        }
    });
    api::ResponseEvent {
        r#type: Some(api::response_event::Type::Finished(
            api::response_event::StreamFinished {
                reason: Some(api::response_event::stream_finished::Reason::Done(
                    api::response_event::stream_finished::Done {},
                )),
                conversation_usage_metadata,
                token_usage: vec![],
                should_refresh_model_config: false,
                request_cost: None,
            },
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forwards_pi_context_usage_to_the_conversation_stream() {
        let event = finished(Some(0.3));
        let Some(api::response_event::Type::Finished(finished)) = event.r#type else {
            panic!("expected a finished response event");
        };
        assert_eq!(
            finished
                .conversation_usage_metadata
                .expect("missing context usage")
                .context_window_usage,
            0.3
        );
    }
}
