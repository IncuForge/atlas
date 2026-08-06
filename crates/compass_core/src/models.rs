use pi_rpc::ThinkingLevel;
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

impl CompassModelInfo {
    pub fn supported_thinking_levels(&self) -> Vec<ThinkingLevel> {
        if !self.reasoning {
            return Vec::new();
        }
        if self.provider.eq_ignore_ascii_case("lmstudio") {
            return vec![ThinkingLevel::Off, ThinkingLevel::High];
        }

        let mapping = self
            .extra
            .get("thinkingLevelMap")
            .and_then(Value::as_object);
        let mut levels: Vec<_> = ThinkingLevel::STANDARD
            .into_iter()
            .filter(|level| {
                mapping
                    .and_then(|mapping| mapping.get(level.as_str()))
                    .is_none_or(|value| !value.is_null())
            })
            .collect();
        for level in [ThinkingLevel::Xhigh, ThinkingLevel::Max] {
            if mapping
                .and_then(|mapping| mapping.get(level.as_str()))
                .is_some_and(|value| !value.is_null())
            {
                levels.push(level);
            }
        }
        levels
    }

    pub fn clamp_thinking_level(&self, requested: ThinkingLevel) -> Option<ThinkingLevel> {
        let supported = self.supported_thinking_levels();
        if supported.contains(&requested) {
            return Some(requested);
        }
        let requested_index = ThinkingLevel::ALL
            .iter()
            .position(|level| *level == requested)?;
        ThinkingLevel::ALL[requested_index..]
            .iter()
            .chain(ThinkingLevel::ALL[..requested_index].iter().rev())
            .copied()
            .find(|level| supported.contains(level))
    }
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
struct AvailableThinkingLevelsData {
    levels: Vec<String>,
}

#[derive(Deserialize)]
struct CommandsData {
    commands: Vec<CompassCommandInfo>,
}

pub fn decode_available_models(data: Value) -> Result<Vec<CompassModelInfo>, serde_json::Error> {
    serde_json::from_value::<AvailableModelsData>(data).map(|data| data.models)
}

/// Decodes Pi's authoritative thinking-level list for the session's current model. Levels Atlas
/// does not model are skipped rather than failing the whole response, so a newer Pi that adds a
/// level does not blank the control.
pub fn decode_available_thinking_levels(
    data: Value,
) -> Result<Vec<ThinkingLevel>, serde_json::Error> {
    serde_json::from_value::<AvailableThinkingLevelsData>(data).map(|data| {
        data.levels
            .iter()
            .filter_map(|level| level.parse::<ThinkingLevel>().ok())
            .collect()
    })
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
