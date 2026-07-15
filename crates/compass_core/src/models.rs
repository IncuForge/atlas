use serde::Deserialize;
use serde_json::{Map, Value};

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CompassModelInfo {
    pub id: String,
    pub name: String,
    pub api: String,
    pub provider: String,
    #[serde(default)]
    pub base_url: Option<String>,
    #[serde(default)]
    pub reasoning: bool,
    #[serde(default)]
    pub input: Vec<String>,
    #[serde(default)]
    pub context_window: Option<u64>,
    #[serde(default)]
    pub max_tokens: Option<u64>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CompassCommandInfo {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub location: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CompassRpcState {
    #[serde(default)]
    pub model: Option<CompassModelInfo>,
    pub thinking_level: String,
    pub is_streaming: bool,
    pub is_compacting: bool,
    #[serde(default)]
    pub session_file: Option<String>,
    pub session_id: String,
    #[serde(default)]
    pub session_name: Option<String>,
    pub auto_compaction_enabled: bool,
    pub message_count: u64,
    pub pending_message_count: u64,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CompassContextUsage {
    pub tokens: Option<u64>,
    pub context_window: u64,
    pub percent: Option<f32>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CompassSessionStats {
    #[serde(default)]
    pub context_usage: Option<CompassContextUsage>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Deserialize)]
struct AvailableModelsData {
    models: Vec<CompassModelInfo>,
}

#[derive(Deserialize)]
struct CommandsData {
    commands: Vec<CompassCommandInfo>,
}

pub fn decode_available_models(data: Value) -> Result<Vec<CompassModelInfo>, serde_json::Error> {
    serde_json::from_value::<AvailableModelsData>(data).map(|data| data.models)
}

pub fn decode_rpc_state(data: Value) -> Result<CompassRpcState, serde_json::Error> {
    serde_json::from_value(data)
}

pub fn decode_session_stats(data: Value) -> Result<CompassSessionStats, serde_json::Error> {
    serde_json::from_value(data)
}

pub fn decode_commands(data: Value) -> Result<Vec<CompassCommandInfo>, serde_json::Error> {
    serde_json::from_value::<CommandsData>(data).map(|data| data.commands)
}

#[cfg(test)]
#[path = "models_tests.rs"]
mod tests;
