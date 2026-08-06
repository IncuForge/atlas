use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use compass_core::{
    decode_available_models, decode_available_thinking_levels, decode_rpc_state,
    decode_session_stats, CompassCommandInfo, CompassEvent, CompassModelInfo, CompassReader,
    CompassRpcState, CompassSessionStats, CompassWriter,
};
use futures::lock::Mutex;
use pi_rpc::{Command, RequestId, ThinkingLevel};
use regex::Regex;
use serde::{Deserialize, Serialize};
use warpui::r#async::executor::BackgroundTask;
use warpui::{Entity, ModelContext, SingletonEntity};

use crate::ai::agent::{api, conversation::AIConversationId};
#[cfg(feature = "local_tty")]
use crate::terminal::local_shell::LocalShellState;

use super::response::{CompassResponseBridge, CompassResponseStart};
use super::runtime::{
    delete_stored_session, load_mcp_server_configs, load_search_backend_configs, model_key,
    CompassLaunchPolicy, CompassMcpServerConfig, CompassProviderConfig, CompassRuntime,
    CompassRuntimeStatus, CompassSearchBackendConfig, CompassStoredSession,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CompassSessionStatus {
    Idle,
    Running,
    Settled,
    Failed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CompassCatalogStatus {
    NotLoaded,
    Loading,
    Ready,
    Failed,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CompassToolState {
    pub name: String,
    pub arguments: serde_json::Value,
    pub result: Option<serde_json::Value>,
    pub is_error: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CompassPackageInfo {
    pub name: String,
    pub description: String,
    pub author: String,
    pub downloads: String,
    pub age: String,
    pub package_type: String,
}

/// Upper bound on tool records retained per session. Pi sessions can issue thousands of tool
/// calls, and every record holds the call's full arguments and result.
const MAX_RETAINED_TOOLS: usize = 256;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CompassSessionState {
    pub status: CompassSessionStatus,
    pub assistant_text: String,
    pub thinking_text: String,
    pub tools: HashMap<String, CompassToolState>,
    /// Insertion order for `tools`, oldest first, used to evict once `MAX_RETAINED_TOOLS` is
    /// exceeded. Each entry retains the tool's full arguments and result, and the whole state is
    /// cloned by `live_sessions`, so an unbounded map grows without limit in long sessions.
    tool_order: VecDeque<String>,
    pub last_error: Option<String>,
    pub available_models: Vec<CompassModelInfo>,
    /// Pi's authoritative thinking levels for the session's current model, when the installed Pi
    /// supports `get_available_thinking_levels`. `None` means Compass must fall back to deriving
    /// them from catalogue metadata. Cleared whenever the model changes.
    pub available_thinking_levels: Option<Vec<ThinkingLevel>>,
    pub rpc_state: Option<CompassRpcState>,
    pub steering_queue: Vec<String>,
    pub follow_up_queue: Vec<String>,
    pub is_compacting: bool,
    pub summarization_retry: Option<CompassSummarizationRetry>,
    pub session_stats: Option<CompassSessionStats>,
    pub session_tree: Option<serde_json::Value>,
    pub fork_messages: Vec<(String, String)>,
}

/// Pi retries compaction and branch-summary requests after transient provider errors. Without
/// this, a retrying compaction is indistinguishable from a stalled one.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CompassSummarizationRetry {
    pub attempt: Option<u64>,
    pub max_attempts: Option<u64>,
    pub error_message: Option<String>,
}

impl CompassSummarizationRetry {
    pub(crate) fn describe(&self) -> String {
        let progress = match (self.attempt, self.max_attempts) {
            (Some(attempt), Some(max)) => format!("Retrying summarization ({attempt}/{max})"),
            (Some(attempt), None) => format!("Retrying summarization (attempt {attempt})"),
            _ => "Retrying summarization".to_owned(),
        };
        match &self.error_message {
            Some(error) if !error.trim().is_empty() => format!("{progress}: {error}"),
            _ => progress,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct CompassLiveSessionInfo {
    pub conversation_id: AIConversationId,
    pub working_directory: PathBuf,
    pub state: CompassSessionState,
}

impl Default for CompassSessionState {
    fn default() -> Self {
        Self {
            status: CompassSessionStatus::Idle,
            assistant_text: String::new(),
            thinking_text: String::new(),
            tools: HashMap::new(),
            tool_order: VecDeque::new(),
            last_error: None,
            available_models: Vec::new(),
            available_thinking_levels: None,
            rpc_state: None,
            steering_queue: Vec::new(),
            follow_up_queue: Vec::new(),
            is_compacting: false,
            summarization_retry: None,
            session_stats: None,
            session_tree: None,
            fork_messages: Vec::new(),
        }
    }
}

struct ManagedCompassSession {
    generation: u64,
    working_directory: PathBuf,
    process: pi_rpc::PiProcess,
    writer: Arc<Mutex<CompassWriter>>,
    reader_task: BackgroundTask,
    /// Drains Pi's stderr. Pi is spawned with stderr piped, so if nothing reads it the pipe fills
    /// and Pi blocks on its next write, silently stalling the session. Pipe capacity is far
    /// smaller on Windows than on Linux or macOS, so an undrained pipe shows up there first.
    stderr_task: BackgroundTask,
    /// Bounded tail of Pi's stderr, used to explain an unexpected exit.
    stderr_tail: Arc<parking_lot::Mutex<String>>,
    state: CompassSessionState,
    response: Option<CompassResponseBridge>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
struct CompassSessionBinding {
    session_file: PathBuf,
    session_id: String,
    working_directory: PathBuf,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct CompassScopedModel {
    pub provider: String,
    pub model_id: String,
    pub thinking_level: Option<String>,
}

impl CompassScopedModel {
    fn pattern(&self) -> String {
        let model = format!("{}/{}", self.provider, self.model_id);
        self.thinking_level
            .as_deref()
            .filter(|level| !level.is_empty())
            .map_or(model.clone(), |level| format!("{model}:{level}"))
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct CompassModelSet {
    pub id: String,
    pub name: String,
    pub models: Vec<CompassScopedModel>,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
struct CompassModelSetsFile {
    active_id: Option<String>,
    sets: Vec<CompassModelSet>,
}

#[derive(Clone, Debug)]
pub(crate) enum CompassSessionsEvent {
    CatalogUpdated,
    RuntimeStatusUpdated,
    CommandsUpdated,
    PackagesUpdated,
    StoredSessionsUpdated,
    ModelSetsUpdated,
    Started {
        conversation_id: AIConversationId,
    },
    Updated {
        conversation_id: AIConversationId,
        event: CompassEvent,
    },
    Failed {
        conversation_id: AIConversationId,
        message: String,
    },
    Ended {
        conversation_id: AIConversationId,
    },
}

pub(crate) struct CompassSessionsModel {
    runtime: CompassRuntime,
    catalog_status: CompassCatalogStatus,
    catalog: Vec<CompassModelInfo>,
    available_models: HashSet<String>,
    provider_configs: HashMap<String, CompassProviderConfig>,
    selected_model: Option<CompassModelInfo>,
    selected_thinking_level: Option<ThinkingLevel>,
    model_selection_generation: u64,
    thinking_selection_generation: u64,
    catalog_error: Option<String>,
    catalog_warning: Option<String>,
    runtime_status: Option<CompassRuntimeStatus>,
    runtime_checking: bool,
    provider_messages: HashMap<String, String>,
    search_backend_configs: HashMap<String, CompassSearchBackendConfig>,
    search_backend_messages: HashMap<String, String>,
    mcp_servers: Vec<CompassMcpServerConfig>,
    mcp_message: Option<String>,
    commands: Vec<CompassCommandInfo>,
    commands_error: Option<String>,
    package_message: Option<String>,
    package_installing: bool,
    package_catalog: Vec<CompassPackageInfo>,
    package_catalog_total: Option<usize>,
    package_catalog_loading: bool,
    package_catalog_error: Option<String>,
    stored_sessions: Vec<CompassStoredSession>,
    stored_sessions_loading: bool,
    stored_sessions_error: Option<String>,
    pending_resume: Option<CompassSessionBinding>,
    model_sets_path: PathBuf,
    model_sets: Vec<CompassModelSet>,
    active_model_set_id: Option<String>,
    session_bindings_path: PathBuf,
    session_bindings: HashMap<String, CompassSessionBinding>,
    sessions: HashMap<AIConversationId, ManagedCompassSession>,
    next_generation: u64,
    next_request_id: u64,
}

impl Entity for CompassSessionsModel {
    type Event = CompassSessionsEvent;
}

impl SingletonEntity for CompassSessionsModel {}

impl CompassSessionsModel {
    pub(crate) fn new(_ctx: &mut ModelContext<Self>) -> Self {
        let session_bindings_path =
            warp_core::paths::state_dir().join("compass-session-bindings.json");
        let session_bindings = load_session_bindings(&session_bindings_path);
        let model_sets_path = warp_core::paths::state_dir().join("compass-model-sets.json");
        let model_sets_file = load_model_sets(&model_sets_path);
        Self {
            runtime: CompassRuntime::default(),
            catalog_status: CompassCatalogStatus::NotLoaded,
            catalog: Vec::new(),
            available_models: HashSet::new(),
            provider_configs: HashMap::new(),
            selected_model: None,
            selected_thinking_level: None,
            model_selection_generation: 0,
            thinking_selection_generation: 0,
            catalog_error: None,
            catalog_warning: None,
            runtime_status: None,
            runtime_checking: false,
            provider_messages: HashMap::new(),
            search_backend_configs: load_search_backend_configs(),
            search_backend_messages: HashMap::new(),
            mcp_servers: load_mcp_server_configs(),
            mcp_message: None,
            commands: Vec::new(),
            commands_error: None,
            package_message: None,
            package_installing: false,
            package_catalog: Vec::new(),
            package_catalog_total: None,
            package_catalog_loading: false,
            package_catalog_error: None,
            stored_sessions: Vec::new(),
            stored_sessions_loading: false,
            stored_sessions_error: None,
            pending_resume: None,
            model_sets_path,
            model_sets: model_sets_file.sets,
            active_model_set_id: model_sets_file.active_id,
            session_bindings_path,
            session_bindings,
            sessions: HashMap::new(),
            next_generation: 1,
            next_request_id: 1,
        }
    }

    pub(crate) fn catalog_status(&self) -> CompassCatalogStatus {
        self.catalog_status
    }

    pub(crate) fn catalog(&self) -> &[CompassModelInfo] {
        &self.catalog
    }

    pub(crate) fn catalog_error(&self) -> Option<&str> {
        self.catalog_error.as_deref()
    }

    pub(crate) fn catalog_warning(&self) -> Option<&str> {
        self.catalog_warning.as_deref()
    }

    pub(crate) fn runtime_status(&self) -> Option<&CompassRuntimeStatus> {
        self.runtime_status.as_ref()
    }

    pub(crate) fn runtime_checking(&self) -> bool {
        self.runtime_checking
    }

    pub(crate) fn refresh_runtime_status(&mut self, ctx: &mut ModelContext<Self>) {
        if self.runtime_checking {
            return;
        }
        self.runtime_checking = true;
        let runtime = CompassRuntime::from_environment();
        #[cfg(feature = "local_tty")]
        let path_future = LocalShellState::handle(ctx).update(ctx, |shell_state, ctx| {
            shell_state.get_interactive_path_env_var(ctx)
        });
        #[cfg(not(feature = "local_tty"))]
        let path_future = futures::FutureExt::boxed(futures::future::ready(None::<Option<String>>));
        ctx.spawn(
            async move {
                let runtime = runtime.with_search_path(path_future.await);
                let status = runtime.inspect().await;
                (runtime, status)
            },
            |model, (runtime, status), ctx| {
                model.runtime_checking = false;
                model.runtime = runtime;
                model.runtime_status = Some(status);
                ctx.emit(CompassSessionsEvent::RuntimeStatusUpdated);
                model.refresh_catalog(ctx);
                model.ensure_commands(ctx);
                ctx.notify();
            },
        );
        ctx.notify();
    }

    pub(crate) fn ensure_catalog(&mut self, ctx: &mut ModelContext<Self>) {
        if self.runtime_status.is_none() {
            self.refresh_runtime_status(ctx);
        } else {
            self.refresh_catalog(ctx);
        }
    }

    pub(crate) fn is_model_available(&self, provider: &str, model_id: &str) -> bool {
        self.available_models
            .contains(&model_key(provider, model_id))
    }

    pub(crate) fn provider_config(&self, provider: &str) -> CompassProviderConfig {
        self.provider_configs
            .get(provider)
            .cloned()
            .unwrap_or_default()
    }

    pub(crate) fn provider_message(&self, provider: &str) -> Option<&str> {
        self.provider_messages.get(provider).map(String::as_str)
    }

    pub(crate) fn search_backend_config(&self, backend: &str) -> CompassSearchBackendConfig {
        self.search_backend_configs
            .get(backend)
            .cloned()
            .unwrap_or_default()
    }

    pub(crate) fn search_backend_message(&self, backend: &str) -> Option<&str> {
        self.search_backend_messages
            .get(backend)
            .map(String::as_str)
    }

    pub(crate) fn refresh_search_backend_configs(&mut self, ctx: &mut ModelContext<Self>) {
        self.search_backend_configs = load_search_backend_configs();
        ctx.notify();
    }

    pub(crate) fn mcp_servers(&self) -> &[CompassMcpServerConfig] {
        &self.mcp_servers
    }

    pub(crate) fn mcp_message(&self) -> Option<&str> {
        self.mcp_message.as_deref()
    }

    pub(crate) fn selected_model(&self) -> Option<&CompassModelInfo> {
        self.selected_model.as_ref()
    }

    pub(crate) fn selected_thinking_level(&self) -> Option<ThinkingLevel> {
        self.selected_thinking_level
    }

    pub(crate) fn model_sets(&self) -> &[CompassModelSet] {
        &self.model_sets
    }

    pub(crate) fn active_model_set_id(&self) -> Option<&str> {
        self.active_model_set_id.as_deref()
    }

    pub(crate) fn active_model_set(&self) -> Option<&CompassModelSet> {
        let active_id = self.active_model_set_id.as_deref()?;
        self.model_sets.iter().find(|set| set.id == active_id)
    }

    pub(crate) fn create_model_set(&mut self, name: String, ctx: &mut ModelContext<Self>) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        let id = uuid::Uuid::new_v4().to_string();
        let models = self
            .selected_model
            .as_ref()
            .map(|model| {
                vec![CompassScopedModel {
                    provider: model.provider.clone(),
                    model_id: model.id.clone(),
                    thinking_level: self
                        .selected_thinking_level
                        .map(|level| level.as_str().to_owned()),
                }]
            })
            .unwrap_or_default();
        self.model_sets.push(CompassModelSet {
            id: id.clone(),
            name: name.to_owned(),
            models,
        });
        self.active_model_set_id = Some(id);
        self.save_model_sets(ctx);
    }

    pub(crate) fn select_model_set(&mut self, id: Option<String>, ctx: &mut ModelContext<Self>) {
        self.active_model_set_id = id.filter(|id| self.model_sets.iter().any(|set| &set.id == id));
        self.save_model_sets(ctx);
    }

    pub(crate) fn delete_model_set(&mut self, id: &str, ctx: &mut ModelContext<Self>) {
        self.model_sets.retain(|set| set.id != id);
        if self.active_model_set_id.as_deref() == Some(id) {
            self.active_model_set_id = None;
        }
        self.save_model_sets(ctx);
    }

    pub(crate) fn toggle_model_in_set(
        &mut self,
        set_id: &str,
        provider: String,
        model_id: String,
        ctx: &mut ModelContext<Self>,
    ) {
        let Some(set) = self.model_sets.iter_mut().find(|set| set.id == set_id) else {
            return;
        };
        if let Some(index) = set
            .models
            .iter()
            .position(|model| model.provider == provider && model.model_id == model_id)
        {
            set.models.remove(index);
        } else {
            set.models.push(CompassScopedModel {
                provider,
                model_id,
                thinking_level: None,
            });
        }
        self.save_model_sets(ctx);
    }

    pub(crate) fn move_model_in_set(
        &mut self,
        set_id: &str,
        index: usize,
        direction: isize,
        ctx: &mut ModelContext<Self>,
    ) {
        let Some(set) = self.model_sets.iter_mut().find(|set| set.id == set_id) else {
            return;
        };
        let target = index.checked_add_signed(direction);
        if let Some(target) = target.filter(|target| *target < set.models.len()) {
            set.models.swap(index, target);
            self.save_model_sets(ctx);
        }
    }

    pub(crate) fn set_model_set_thinking(
        &mut self,
        set_id: &str,
        provider: &str,
        model_id: &str,
        thinking_level: Option<String>,
        ctx: &mut ModelContext<Self>,
    ) {
        let Some(model) = self
            .model_sets
            .iter_mut()
            .find(|set| set.id == set_id)
            .and_then(|set| {
                set.models
                    .iter_mut()
                    .find(|model| model.provider == provider && model.model_id == model_id)
            })
        else {
            return;
        };
        model.thinking_level = thinking_level;
        self.save_model_sets(ctx);
    }

    fn save_model_sets(&self, ctx: &mut ModelContext<Self>) {
        save_model_sets(
            &self.model_sets_path,
            &CompassModelSetsFile {
                active_id: self.active_model_set_id.clone(),
                sets: self.model_sets.clone(),
            },
        );
        ctx.emit(CompassSessionsEvent::ModelSetsUpdated);
        ctx.notify();
    }

    pub(crate) fn commands(&self) -> &[CompassCommandInfo] {
        &self.commands
    }

    pub(crate) fn commands_error(&self) -> Option<&str> {
        self.commands_error.as_deref()
    }

    pub(crate) fn package_message(&self) -> Option<&str> {
        self.package_message.as_deref()
    }

    pub(crate) fn package_installing(&self) -> bool {
        self.package_installing
    }

    pub(crate) fn package_catalog(&self) -> &[CompassPackageInfo] {
        &self.package_catalog
    }

    pub(crate) fn package_catalog_total(&self) -> Option<usize> {
        self.package_catalog_total
    }

    pub(crate) fn package_catalog_loading(&self) -> bool {
        self.package_catalog_loading
    }

    pub(crate) fn package_catalog_error(&self) -> Option<&str> {
        self.package_catalog_error.as_deref()
    }

    pub(crate) fn stored_sessions(&self) -> &[CompassStoredSession] {
        &self.stored_sessions
    }

    pub(crate) fn stored_sessions_loading(&self) -> bool {
        self.stored_sessions_loading
    }

    pub(crate) fn stored_sessions_error(&self) -> Option<&str> {
        self.stored_sessions_error.as_deref()
    }

    pub(crate) fn refresh_stored_sessions(&mut self, ctx: &mut ModelContext<Self>) {
        if self.stored_sessions_loading {
            return;
        }
        self.stored_sessions_loading = true;
        self.stored_sessions_error = None;
        let runtime = self.runtime.clone();
        ctx.spawn(
            async move { runtime.load_stored_sessions().await },
            |model, result, ctx| {
                model.stored_sessions_loading = false;
                match result {
                    Ok(sessions) => model.stored_sessions = sessions,
                    Err(error) => model.stored_sessions_error = Some(error),
                }
                ctx.emit(CompassSessionsEvent::StoredSessionsUpdated);
                ctx.notify();
            },
        );
        ctx.notify();
    }

    pub(crate) fn prepare_resume(
        &mut self,
        session_file: PathBuf,
        session_id: String,
        working_directory: PathBuf,
    ) {
        self.pending_resume = Some(CompassSessionBinding {
            session_file,
            session_id,
            working_directory,
        });
    }

    pub(crate) fn refresh_package_catalog(&mut self, ctx: &mut ModelContext<Self>) {
        self.load_package_catalog(None, ctx);
    }

    pub(crate) fn search_package_catalog(
        &mut self,
        query: String,
        ctx: &mut ModelContext<Self>,
    ) {
        self.load_package_catalog(
            (!query.trim().is_empty()).then(|| query.trim().to_owned()),
            ctx,
        );
    }

    fn load_package_catalog(
        &mut self,
        query: Option<String>,
        ctx: &mut ModelContext<Self>,
    ) {
        if self.package_catalog_loading {
            return;
        }
        self.package_catalog_loading = true;
        self.package_catalog_error = None;
        ctx.spawn(fetch_pi_package_catalog(query), |model, result, ctx| {
            model.package_catalog_loading = false;
            match result {
                Ok((packages, total)) => {
                    model.package_catalog = packages;
                    model.package_catalog_total = total;
                }
                Err(message) => model.package_catalog_error = Some(message),
            }
            ctx.emit(CompassSessionsEvent::PackagesUpdated);
            ctx.notify();
        });
        ctx.notify();
    }

    pub(crate) fn install_package(&mut self, source: String, ctx: &mut ModelContext<Self>) {
        if self.package_installing {
            return;
        }
        self.package_installing = true;
        self.package_message = Some(format!("Installing {source}…"));
        let runtime = self.runtime.clone();
        ctx.spawn(
            async move { runtime.install_package(source).await },
            |model, result, ctx| {
                model.package_installing = false;
                model.package_message = Some(match result {
                    Ok(message) => message,
                    Err(message) => format!("Install failed: {message}"),
                });
                model.refresh_commands(ctx);
                ctx.notify();
            },
        );
        ctx.notify();
    }

    pub(crate) fn refresh_commands(&mut self, ctx: &mut ModelContext<Self>) {
        let runtime = self.runtime.clone();
        self.commands_error = None;
        ctx.spawn(
            async move { runtime.load_commands().await },
            |model, result, ctx| {
                match result {
                    Ok(commands) => model.commands = commands,
                    Err(message) => model.commands_error = Some(message),
                }
                ctx.emit(CompassSessionsEvent::CommandsUpdated);
                ctx.notify();
            },
        );
    }

    pub(crate) fn ensure_commands(&mut self, ctx: &mut ModelContext<Self>) {
        if self.commands.is_empty() && self.commands_error.is_none() {
            self.refresh_commands(ctx);
        }
    }

    pub(crate) fn set_default_model(
        &mut self,
        provider: String,
        model_id: String,
        ctx: &mut ModelContext<Self>,
    ) {
        self.catalog_error = None;
        self.model_selection_generation = self.model_selection_generation.saturating_add(1);
        let selection_generation = self.model_selection_generation;
        let previous_model = self.selected_model.clone();
        if let Some(selected) = self
            .catalog
            .iter()
            .find(|model| model.provider == provider && model.id == model_id)
            .cloned()
        {
            self.selected_thinking_level = self
                .selected_thinking_level
                .and_then(|level| selected.clamp_thinking_level(level));
            self.selected_model = Some(selected);
        }
        let runtime = self.runtime.clone();
        ctx.spawn(
            async move { runtime.set_default_model(provider, model_id).await },
            move |model, result, ctx| {
                if model.model_selection_generation != selection_generation {
                    return;
                }
                match result {
                    Ok((selected, thinking_level)) => {
                        let thinking_level =
                            thinking_level.and_then(|level| selected.clamp_thinking_level(level));
                        model.apply_model_to_live_sessions(&selected, ctx);
                        if let Some(level) = thinking_level {
                            model.apply_thinking_level_to_live_sessions(level, ctx);
                        }
                        model.selected_model = Some(selected);
                        model.selected_thinking_level = thinking_level;
                    }
                    Err(message) => {
                        model.selected_model = previous_model;
                        model.catalog_error = Some(message);
                    }
                }
                ctx.emit(CompassSessionsEvent::CatalogUpdated);
                ctx.notify();
            },
        );
        ctx.emit(CompassSessionsEvent::CatalogUpdated);
        ctx.notify();
    }

    pub(crate) fn set_default_thinking_level(
        &mut self,
        level: ThinkingLevel,
        ctx: &mut ModelContext<Self>,
    ) {
        let supported = self
            .selected_model
            .as_ref()
            .is_some_and(|model| model.supported_thinking_levels().contains(&level));
        if !supported {
            return;
        }

        self.catalog_error = None;
        self.thinking_selection_generation = self.thinking_selection_generation.saturating_add(1);
        let selection_generation = self.thinking_selection_generation;
        let previous_level = self.selected_thinking_level;
        self.selected_thinking_level = Some(level);
        let runtime = self.runtime.clone();
        ctx.spawn(
            async move { runtime.set_default_thinking_level(level).await },
            move |model, result, ctx| {
                if model.thinking_selection_generation != selection_generation {
                    return;
                }
                match result {
                    Ok(()) => {
                        model.apply_thinking_level_to_live_sessions(level, ctx);
                        model.selected_thinking_level = Some(level);
                    }
                    Err(message) => {
                        model.selected_thinking_level = previous_level;
                        model.catalog_error = Some(message);
                    }
                }
                ctx.emit(CompassSessionsEvent::CatalogUpdated);
                ctx.notify();
            },
        );
        ctx.emit(CompassSessionsEvent::CatalogUpdated);
        ctx.notify();
    }

    pub(crate) fn save_provider_config(
        &mut self,
        provider: String,
        base_url: String,
        api_key: String,
        ctx: &mut ModelContext<Self>,
    ) {
        self.provider_messages
            .insert(provider.clone(), "Saving…".to_owned());
        let runtime = self.runtime.clone();
        ctx.spawn(
            async move {
                runtime
                    .save_provider_config(provider.clone(), base_url, api_key)
                    .await
                    .map(|message| (provider, message))
            },
            |model, result, ctx| {
                match result {
                    Ok((provider, message)) => {
                        model.provider_messages.insert(provider, message);
                        model.catalog_status = CompassCatalogStatus::NotLoaded;
                        model.refresh_catalog(ctx);
                    }
                    Err(message) => {
                        model.catalog_error = Some(message);
                    }
                }
                ctx.notify();
            },
        );
        ctx.notify();
    }

    pub(crate) fn save_custom_provider(
        &mut self,
        provider: String,
        api: String,
        base_url: String,
        api_key: String,
        model_ids: Vec<String>,
        ctx: &mut ModelContext<Self>,
    ) {
        self.provider_messages
            .insert(provider.clone(), "Saving custom provider…".to_owned());
        let runtime = self.runtime.clone();
        ctx.spawn(
            async move {
                runtime
                    .save_custom_provider(provider.clone(), api, base_url, api_key, model_ids)
                    .await
                    .map(|message| (provider, message))
            },
            |model, result, ctx| {
                match result {
                    Ok((provider, message)) => {
                        model.provider_messages.insert(provider, message);
                        model.catalog_status = CompassCatalogStatus::NotLoaded;
                        model.refresh_catalog(ctx);
                    }
                    Err(message) => model.catalog_error = Some(message),
                }
                ctx.notify();
            },
        );
        ctx.notify();
    }

    pub(crate) fn save_mcp_server(
        &mut self,
        name: String,
        command: String,
        args: Vec<String>,
        url: String,
        ctx: &mut ModelContext<Self>,
    ) {
        self.mcp_message = Some("Saving MCP server…".to_owned());
        let runtime = self.runtime.clone();
        ctx.spawn(
            async move { runtime.save_mcp_server(name, command, args, url).await },
            |model, result, ctx| {
                model.mcp_message = Some(match result {
                    Ok(message) => message,
                    Err(message) => format!("MCP save failed: {message}"),
                });
                model.mcp_servers = load_mcp_server_configs();
                ctx.notify();
            },
        );
        ctx.notify();
    }

    pub(crate) fn delete_mcp_server(&mut self, name: String, ctx: &mut ModelContext<Self>) {
        self.mcp_message = Some(format!("Removing {name}…"));
        let runtime = self.runtime.clone();
        ctx.spawn(
            async move { runtime.delete_mcp_server(name).await },
            |model, result, ctx| {
                model.mcp_message = Some(match result {
                    Ok(message) => message,
                    Err(message) => format!("MCP removal failed: {message}"),
                });
                model.mcp_servers = load_mcp_server_configs();
                ctx.notify();
            },
        );
        ctx.notify();
    }

    pub(crate) fn save_search_backend_config(
        &mut self,
        backend: String,
        credential_field: Option<String>,
        credential: String,
        ctx: &mut ModelContext<Self>,
    ) {
        self.search_backend_messages
            .insert(backend.clone(), "Saving…".to_owned());
        let runtime = self.runtime.clone();
        ctx.spawn(
            async move {
                runtime
                    .save_search_backend_config(backend.clone(), credential_field, credential)
                    .await
                    .map(|message| (backend, message))
            },
            |model, result, ctx| {
                match result {
                    Ok((backend, message)) => {
                        model.search_backend_messages.insert(backend, message);
                        model.search_backend_configs = load_search_backend_configs();
                    }
                    Err(message) => model.package_message = Some(format!("Save failed: {message}")),
                }
                ctx.notify();
            },
        );
        ctx.notify();
    }

    pub(crate) fn check_provider_health(
        &mut self,
        provider: String,
        model_id: String,
        ctx: &mut ModelContext<Self>,
    ) {
        self.provider_messages
            .insert(provider.clone(), "Checking API…".to_owned());
        let runtime = self.runtime.clone();
        ctx.spawn(
            async move {
                let result = runtime
                    .check_provider_health(provider.clone(), model_id)
                    .await;
                match result {
                    Ok(message) => Ok((provider, message)),
                    Err(message) => Err((provider, message)),
                }
            },
            |model, result, ctx| {
                match result {
                    Ok((provider, message)) => {
                        model.provider_messages.insert(provider, message);
                    }
                    Err((provider, message)) => {
                        model
                            .provider_messages
                            .insert(provider, format!("Health check failed: {message}"));
                    }
                }
                ctx.notify();
            },
        );
        ctx.notify();
    }

    fn apply_model_to_live_sessions(
        &mut self,
        selected: &CompassModelInfo,
        ctx: &mut ModelContext<Self>,
    ) {
        let sessions: Vec<_> = self
            .sessions
            .iter()
            .map(|(conversation_id, session)| {
                (
                    *conversation_id,
                    session.generation,
                    Arc::clone(&session.writer),
                )
            })
            .collect();
        for (conversation_id, generation, writer) in sessions {
            let request_id = self.next_request_id("set-model");
            let provider = selected.provider.clone();
            let model_id = selected.id.clone();
            ctx.spawn(
                async move {
                    writer
                        .lock()
                        .await
                        .set_model(Some(request_id), provider, model_id)
                        .await
                        .map_err(|error| error.to_string())
                },
                move |model, result, ctx| {
                    if let Err(message) = result {
                        model.fail_session(conversation_id, generation, message, ctx);
                    }
                },
            );
        }
    }

    fn apply_thinking_level_to_live_sessions(
        &mut self,
        level: ThinkingLevel,
        ctx: &mut ModelContext<Self>,
    ) {
        let sessions: Vec<_> = self
            .sessions
            .iter()
            .map(|(conversation_id, session)| {
                (
                    *conversation_id,
                    session.generation,
                    Arc::clone(&session.writer),
                )
            })
            .collect();
        for (conversation_id, generation, writer) in sessions {
            let request_id = self.next_request_id("set-thinking-level");
            ctx.spawn(
                async move {
                    writer
                        .lock()
                        .await
                        .set_thinking_level(Some(request_id), level)
                        .await
                        .map_err(|error| error.to_string())
                },
                move |model, result, ctx| {
                    if let Err(message) = result {
                        model.fail_session(conversation_id, generation, message, ctx);
                    }
                },
            );
        }
    }

    pub(crate) fn refresh_catalog(&mut self, ctx: &mut ModelContext<Self>) {
        if matches!(
            self.catalog_status,
            CompassCatalogStatus::Loading | CompassCatalogStatus::Ready
        ) {
            return;
        }
        self.catalog_status = CompassCatalogStatus::Loading;
        self.catalog_error = None;
        self.catalog_warning = None;
        let runtime = self.runtime.clone();
        ctx.spawn(
            async move { runtime.load_model_catalog().await },
            |model, result, ctx| {
                match result {
                    Ok(snapshot) => {
                        model.catalog = snapshot.models;
                        model.available_models = snapshot.available_models;
                        model.provider_configs = snapshot.provider_configs;
                        model.selected_thinking_level =
                            snapshot.selected_model.as_ref().and_then(|selected| {
                                snapshot
                                    .thinking_level
                                    .and_then(|level| selected.clamp_thinking_level(level))
                            });
                        model.selected_model = snapshot.selected_model;
                        model.catalog_warning = snapshot.warning;
                        model.catalog_status = CompassCatalogStatus::Ready;
                    }
                    Err(message) => {
                        model.catalog_error = Some(message);
                        model.catalog_status = CompassCatalogStatus::Failed;
                    }
                }
                ctx.emit(CompassSessionsEvent::CatalogUpdated);
                ctx.notify();
            },
        );
        ctx.notify();
    }

    pub(crate) fn retry_catalog(&mut self, ctx: &mut ModelContext<Self>) {
        self.catalog_status = CompassCatalogStatus::NotLoaded;
        self.refresh_runtime_status(ctx);
    }

    pub(crate) fn session_state(
        &self,
        conversation_id: AIConversationId,
    ) -> Option<&CompassSessionState> {
        self.sessions
            .get(&conversation_id)
            .map(|session| &session.state)
    }

    /// Explains an unexpected Pi exit using the tail of its stderr, which is where Node and Pi
    /// report the actual cause. Without this the user only sees that the process exited.
    fn describe_session_exit(&self, conversation_id: AIConversationId) -> String {
        const BASE: &str = "Pi RPC process exited";
        let Some(session) = self.sessions.get(&conversation_id) else {
            return BASE.to_owned();
        };
        let tail = session.stderr_tail.lock();
        let detail = tail
            .lines()
            .rev()
            .find(|line| !line.trim().is_empty())
            .unwrap_or_default()
            .trim();
        if detail.is_empty() {
            BASE.to_owned()
        } else {
            format!("{BASE}: {detail}")
        }
    }

    /// Thinking levels to offer for `conversation_id`, preferring Pi's authoritative answer for
    /// the session's live model over the globally selected catalogue entry.
    pub(crate) fn session_thinking_levels(
        &self,
        conversation_id: Option<AIConversationId>,
    ) -> Vec<ThinkingLevel> {
        let session_levels = conversation_id
            .and_then(|conversation_id| self.session_state(conversation_id))
            .map(CompassSessionState::thinking_levels)
            .unwrap_or_default();
        if !session_levels.is_empty() {
            return session_levels;
        }
        self.selected_model()
            .map(CompassModelInfo::supported_thinking_levels)
            .unwrap_or_default()
    }

    pub(crate) fn live_sessions(&self) -> Vec<CompassLiveSessionInfo> {
        self.sessions
            .iter()
            .map(|(conversation_id, session)| CompassLiveSessionInfo {
                conversation_id: *conversation_id,
                working_directory: session.working_directory.clone(),
                state: session.state.clone(),
            })
            .collect()
    }

    pub(crate) fn last_assistant_text(&self, conversation_id: AIConversationId) -> Option<&str> {
        self.session_state(conversation_id)
            .map(|state| state.assistant_text.as_str())
    }

    pub(crate) fn is_session_running(&self, conversation_id: AIConversationId) -> bool {
        self.session_state(conversation_id)
            .is_some_and(|state| state.status == CompassSessionStatus::Running)
    }

    pub(crate) fn queue_follow_up(
        &mut self,
        conversation_id: AIConversationId,
        message: String,
        ctx: &mut ModelContext<Self>,
    ) -> Result<(), String> {
        if !self.is_session_running(conversation_id) {
            return Err("The Pi session is not currently generating a response".to_owned());
        }
        self.send_session_commands(
            conversation_id,
            vec![Command::FollowUp {
                id: None,
                message,
                images: Vec::new(),
            }],
            ctx,
        );
        Ok(())
    }

    pub(crate) fn respond_to_extension_ui(
        &mut self,
        conversation_id: AIConversationId,
        request_id: String,
        value: Option<String>,
        confirmed: Option<bool>,
        cancelled: Option<bool>,
        ctx: &mut ModelContext<Self>,
    ) {
        self.send_session_commands(
            conversation_id,
            vec![Command::ExtensionUiResponse {
                id: request_id,
                value,
                confirmed,
                cancelled,
            }],
            ctx,
        );
    }

    pub(crate) fn refresh_session_details(
        &mut self,
        conversation_id: AIConversationId,
        ctx: &mut ModelContext<Self>,
    ) {
        self.send_session_commands(
            conversation_id,
            vec![
                Command::GetState { id: None },
                // Pi 0.83 and newer answer authoritatively for the session's current model.
                // Older versions reject this and Compass keeps deriving levels from metadata.
                Command::GetAvailableThinkingLevels { id: None },
                Command::GetSessionStats { id: None },
                Command::GetTree { id: None },
                Command::GetForkMessages { id: None },
            ],
            ctx,
        );
    }

    pub(crate) fn execute_builtin_command(
        &mut self,
        conversation_id: AIConversationId,
        name: &str,
        argument: Option<&str>,
        ctx: &mut ModelContext<Self>,
    ) -> Result<String, String> {
        if !self.sessions.contains_key(&conversation_id) {
            return Err(format!("/{name} requires a running Pi session"));
        }

        let (commands, message) = match name {
            "name" => {
                let name = argument.ok_or_else(|| "/name requires a session name".to_owned())?;
                (
                    vec![Command::SetSessionName {
                        id: None,
                        name: name.to_owned(),
                    }],
                    format!("Renaming the Pi session to {name}"),
                )
            }
            "compact" => (
                vec![Command::Compact {
                    id: None,
                    custom_instructions: argument.map(ToOwned::to_owned),
                }],
                "Pi context compaction started".to_owned(),
            ),
            "new" => (
                vec![
                    Command::NewSession {
                        id: None,
                        parent_session: None,
                    },
                    Command::GetState { id: None },
                    Command::GetSessionStats { id: None },
                ],
                "Starting a new Pi session".to_owned(),
            ),
            "clone" => (
                vec![Command::Clone { id: None }, Command::GetState { id: None }],
                "Cloning the current Pi session branch".to_owned(),
            ),
            "export" => (
                vec![Command::ExportHtml {
                    id: None,
                    output_path: argument.map(ToOwned::to_owned),
                }],
                "Exporting the current Pi session".to_owned(),
            ),
            "import" => {
                let path =
                    argument.ok_or_else(|| "/import requires a JSONL file path".to_owned())?;
                let path = PathBuf::from(path);
                if !path.is_file() {
                    return Err(format!("Pi session file not found: {}", path.display()));
                }
                (
                    vec![
                        Command::SwitchSession {
                            id: None,
                            session_path: path.to_string_lossy().into_owned(),
                        },
                        Command::GetState { id: None },
                    ],
                    format!("Importing Pi session {}", path.display()),
                )
            }
            "fork" => {
                let Some(entry_id) = argument else {
                    self.send_session_commands(
                        conversation_id,
                        vec![Command::GetForkMessages { id: None }],
                        ctx,
                    );
                    return Err(
                        "Choose a branch point from the Pi session tree before forking".to_owned(),
                    );
                };
                (
                    vec![
                        Command::Fork {
                            id: None,
                            entry_id: entry_id.to_owned(),
                        },
                        Command::GetState { id: None },
                    ],
                    "Forking the Pi session".to_owned(),
                )
            }
            _ => return Err(format!("/{name} is not a Pi RPC command")),
        };
        self.send_session_commands(conversation_id, commands, ctx);
        Ok(message)
    }

    pub(crate) fn fork_session(
        &mut self,
        conversation_id: AIConversationId,
        entry_id: String,
        ctx: &mut ModelContext<Self>,
    ) -> Result<String, String> {
        self.execute_builtin_command(conversation_id, "fork", Some(&entry_id), ctx)
    }

    fn send_session_commands(
        &mut self,
        conversation_id: AIConversationId,
        commands: Vec<Command>,
        ctx: &mut ModelContext<Self>,
    ) {
        let Some(session) = self.sessions.get(&conversation_id) else {
            return;
        };
        let generation = session.generation;
        let writer = Arc::clone(&session.writer);
        ctx.spawn(
            async move {
                let mut writer = writer.lock().await;
                for command in commands {
                    writer
                        .send(&command)
                        .await
                        .map_err(|error| error.to_string())?;
                }
                Ok(())
            },
            move |model, result, ctx| {
                if let Err(message) = result {
                    model.fail_session(conversation_id, generation, message, ctx);
                }
            },
        );
    }

    fn launch_policy(
        &self,
        profile: &api::CompassProfilePolicy,
        web_search_enabled: bool,
    ) -> CompassLaunchPolicy {
        let denied_mcp = profile.mcp_denylist.iter().collect::<HashSet<_>>();
        let mcp_servers = if !profile.mcp_allowlist.is_empty() {
            Some(
                profile
                    .mcp_allowlist
                    .iter()
                    .filter(|name| !denied_mcp.contains(name))
                    .cloned()
                    .collect::<Vec<_>>(),
            )
        } else if !profile.mcp_denylist.is_empty() {
            Some(
                self.mcp_servers
                    .iter()
                    .map(|server| &server.name)
                    .filter(|name| !denied_mcp.contains(name))
                    .cloned()
                    .collect::<Vec<_>>(),
            )
        } else {
            None
        };

        let denied_skills = profile.skill_denylist.iter().collect::<HashSet<_>>();
        let skill_paths = if !profile.skill_allowlist.is_empty() {
            Some(
                profile
                    .skill_allowlist
                    .iter()
                    .filter(|path| !denied_skills.contains(path))
                    .map(PathBuf::from)
                    .collect::<Vec<_>>(),
            )
        } else if !profile.skill_denylist.is_empty() {
            let mut paths = self
                .commands
                .iter()
                .filter(|command| command.source.eq_ignore_ascii_case("skill"))
                .filter_map(|command| command.location.as_ref())
                .filter(|path| !denied_skills.contains(path))
                .map(PathBuf::from)
                .collect::<Vec<_>>();
            paths.sort();
            paths.dedup();
            // A denylist can only be converted to Pi's explicit --skill arguments once the
            // installed skill inventory is available. Leaving skills unrestricted is safer
            // than accidentally disabling every skill during a transient discovery failure.
            (!paths.is_empty()).then_some(paths)
        } else {
            None
        };

        CompassLaunchPolicy {
            provider: profile.provider.clone(),
            model: profile.model.clone(),
            web_search_enabled,
            mcp_servers,
            skill_paths,
        }
    }

    fn start_session(
        &mut self,
        conversation_id: AIConversationId,
        working_directory: &Path,
        policy: &api::CompassProfilePolicy,
        web_search_enabled: bool,
        ctx: &mut ModelContext<Self>,
    ) -> Result<(), String> {
        let binding_key = conversation_id.to_string();
        let pending_binding = self
            .pending_resume
            .as_ref()
            .is_some_and(|binding| binding.working_directory == working_directory)
            .then(|| self.pending_resume.take())
            .flatten();
        if let Some(binding) = pending_binding {
            self.session_bindings.insert(binding_key.clone(), binding);
            save_session_bindings(&self.session_bindings_path, &self.session_bindings);
        }
        let session_file =
            resumable_session_file(self.session_bindings.get(&binding_key), working_directory);
        if self.session_bindings.contains_key(&binding_key) && session_file.is_none() {
            self.session_bindings.remove(&binding_key);
            save_session_bindings(&self.session_bindings_path, &self.session_bindings);
        }
        let model_scope = self
            .active_model_set()
            .map(|set| {
                set.models
                    .iter()
                    .map(CompassScopedModel::pattern)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let launch_policy = self.launch_policy(policy, web_search_enabled);
        let session = self
            .runtime
            .launch(
                working_directory,
                session_file.as_deref(),
                &model_scope,
                &launch_policy,
            )
            .map_err(|error| error.to_string())?;
        let (mut process, writer, reader) = session.into_parts();
        let generation = self.next_generation;
        self.next_generation = self.next_generation.saturating_add(1);
        let writer = Arc::new(Mutex::new(writer));
        let reader_task = spawn_reader(conversation_id, generation, reader, ctx);
        let stderr_tail = Arc::new(parking_lot::Mutex::new(String::new()));
        let stderr_task = spawn_stderr_drain(process.take_stderr(), stderr_tail.clone(), ctx);

        self.sessions.insert(
            conversation_id,
            ManagedCompassSession {
                generation,
                working_directory: working_directory.to_path_buf(),
                process,
                writer,
                reader_task,
                stderr_task,
                stderr_tail,
                state: CompassSessionState::default(),
                response: None,
            },
        );
        self.refresh_pi_state(conversation_id, ctx);
        ctx.emit(CompassSessionsEvent::Started { conversation_id });
        ctx.notify();
        Ok(())
    }

    pub(crate) fn begin_response(
        &mut self,
        conversation_id: AIConversationId,
        working_directory: &Path,
        response_start: CompassResponseStart,
        message: String,
        policy: &api::CompassProfilePolicy,
        web_search_enabled: bool,
        cancellation_rx: futures::channel::oneshot::Receiver<()>,
        ctx: &mut ModelContext<Self>,
    ) -> Result<api::ResponseStream, String> {
        if self
            .sessions
            .get(&conversation_id)
            .is_some_and(|session| session.state.status == CompassSessionStatus::Failed)
        {
            self.remove_session(conversation_id, ctx);
        }
        let started_session = !self.sessions.contains_key(&conversation_id);
        if started_session {
            self.start_session(
                conversation_id,
                working_directory,
                policy,
                web_search_enabled,
                ctx,
            )?;
        }
        let model_request_id = self.next_request_id("prompt-model");
        let thinking_request_id = self.next_request_id("prompt-thinking");
        let request_id = self.next_request_id("prompt");
        let use_scope_startup_model = started_session && self.active_model_set().is_some();
        let profile_model = policy
            .provider
            .as_ref()
            .zip(policy.model.as_ref())
            .map(|(provider, model)| (provider.clone(), model.clone()));
        let selected_model = profile_model.or_else(|| {
            (!use_scope_startup_model)
                .then(|| {
                    self.selected_model
                        .as_ref()
                        .map(|model| (model.provider.clone(), model.id.clone()))
                })
                .flatten()
        });
        let selected_thinking_level = (!use_scope_startup_model)
            .then_some(self.selected_thinking_level)
            .flatten();
        let Some(session) = self.sessions.get_mut(&conversation_id) else {
            return Err("Compass session is not running".to_owned());
        };
        if session.state.status == CompassSessionStatus::Running {
            return Err("Compass is already handling a request in this conversation".to_owned());
        }

        let (response, stream) = CompassResponseBridge::start(response_start);
        session.response = Some(response);
        session.state.status = CompassSessionStatus::Running;
        session.state.assistant_text.clear();
        session.state.thinking_text.clear();
        session.state.last_error = None;
        let generation = session.generation;
        let writer = Arc::clone(&session.writer);
        ctx.spawn(
            async move {
                let mut writer = writer.lock().await;
                if let Some((provider, model_id)) = selected_model {
                    writer
                        .set_model(Some(model_request_id), provider, model_id)
                        .await
                        .map_err(|error| error.to_string())?;
                }
                if let Some(level) = selected_thinking_level {
                    writer
                        .set_thinking_level(Some(thinking_request_id), level)
                        .await
                        .map_err(|error| error.to_string())?;
                }
                writer
                    .prompt(Some(request_id), message, Vec::new(), None)
                    .await
                    .map_err(|error| error.to_string())
            },
            move |model, result, ctx| {
                if let Err(message) = result {
                    model.fail_session(conversation_id, generation, message, ctx);
                }
            },
        );
        ctx.spawn(
            async move {
                let _ = cancellation_rx.await;
            },
            move |model, (), ctx| {
                model.abort_if_current(conversation_id, generation, ctx);
            },
        );
        ctx.notify();
        Ok(stream)
    }

    fn abort_if_current(
        &mut self,
        conversation_id: AIConversationId,
        generation: u64,
        ctx: &mut ModelContext<Self>,
    ) {
        let request_id = self.next_request_id("abort");
        let Some(session) = self.sessions.get(&conversation_id).filter(|session| {
            session.generation == generation
                && session.state.status == CompassSessionStatus::Running
        }) else {
            return;
        };
        let writer = Arc::clone(&session.writer);
        ctx.spawn(
            async move {
                writer
                    .lock()
                    .await
                    .abort(Some(request_id))
                    .await
                    .map_err(|error| error.to_string())
            },
            move |model, result, ctx| {
                if let Err(message) = result {
                    model.fail_session(conversation_id, generation, message, ctx);
                }
            },
        );
    }

    pub(crate) fn remove_session(
        &mut self,
        conversation_id: AIConversationId,
        ctx: &mut ModelContext<Self>,
    ) {
        if let Some(mut session) = self.sessions.remove(&conversation_id) {
            session.reader_task.abort();
            if let Err(error) = session.process.terminate() {
                log::debug!("Compass Pi process already exited: {error}");
            }
            ctx.emit(CompassSessionsEvent::Ended { conversation_id });
            ctx.notify();
        }
    }

    pub(crate) fn has_session_binding(&self, conversation_id: AIConversationId) -> bool {
        self.session_bindings
            .contains_key(&conversation_id.to_string())
    }

    pub(crate) fn session_working_directory(
        &self,
        conversation_id: AIConversationId,
    ) -> Option<PathBuf> {
        self.session_bindings
            .get(&conversation_id.to_string())
            .filter(|binding| binding.session_file.is_file() && binding.working_directory.is_dir())
            .map(|binding| binding.working_directory.clone())
    }

    pub(crate) fn remove_conversation(
        &mut self,
        conversation_id: AIConversationId,
        delete_persisted_session: bool,
        ctx: &mut ModelContext<Self>,
    ) -> Result<(), String> {
        self.remove_session(conversation_id, ctx);
        let key = conversation_id.to_string();
        let Some(binding) = self.session_bindings.get(&key).cloned() else {
            return Ok(());
        };

        if delete_persisted_session {
            delete_stored_session(&binding.session_file)?;
            self.stored_sessions
                .retain(|session| session.path != binding.session_file);
            ctx.emit(CompassSessionsEvent::StoredSessionsUpdated);
        }

        self.session_bindings.remove(&key);
        save_session_bindings(&self.session_bindings_path, &self.session_bindings);
        ctx.notify();
        Ok(())
    }

    pub(crate) fn delete_stored_session(
        &mut self,
        session_file: &Path,
        ctx: &mut ModelContext<Self>,
    ) {
        let is_active = self.sessions.keys().any(|conversation_id| {
            self.session_bindings
                .get(&conversation_id.to_string())
                .is_some_and(|binding| binding.session_file == session_file)
        });
        let result = if is_active {
            Err("Close the active Compass conversation before deleting its Pi session.".to_owned())
        } else {
            delete_stored_session(session_file)
        };

        match result {
            Ok(()) => {
                self.stored_sessions
                    .retain(|session| session.path != session_file);
                self.session_bindings
                    .retain(|_, binding| binding.session_file != session_file);
                save_session_bindings(&self.session_bindings_path, &self.session_bindings);
                self.stored_sessions_error = None;
            }
            Err(error) => self.stored_sessions_error = Some(error),
        }
        ctx.emit(CompassSessionsEvent::StoredSessionsUpdated);
        ctx.notify();
    }

    fn next_request_id(&mut self, operation: &str) -> RequestId {
        let sequence = self.next_request_id;
        self.next_request_id = self.next_request_id.saturating_add(1);
        RequestId::new(format!("atlas-{operation}-{sequence}"))
    }

    fn refresh_pi_state(
        &mut self,
        conversation_id: AIConversationId,
        ctx: &mut ModelContext<Self>,
    ) {
        let models_request_id = self.next_request_id("models");
        let state_request_id = self.next_request_id("state");
        let Some(session) = self.sessions.get(&conversation_id) else {
            return;
        };
        let generation = session.generation;
        let writer = Arc::clone(&session.writer);
        ctx.spawn(
            async move {
                let mut writer = writer.lock().await;
                writer
                    .get_available_models(Some(models_request_id))
                    .await
                    .map_err(|error| error.to_string())?;
                writer
                    .get_state(Some(state_request_id))
                    .await
                    .map_err(|error| error.to_string())
            },
            move |model, result, ctx| {
                if let Err(message) = result {
                    model.fail_session(conversation_id, generation, message, ctx);
                }
            },
        );
    }

    fn apply_event(
        &mut self,
        conversation_id: AIConversationId,
        generation: u64,
        event: CompassEvent,
        ctx: &mut ModelContext<Self>,
    ) {
        let mut request_session_stats = false;
        let Some(session) = self
            .sessions
            .get_mut(&conversation_id)
            .filter(|session| session.generation == generation)
        else {
            return;
        };
        match &event {
            CompassEvent::CommandResponse(response)
                if !response.success
                    && matches!(
                        response.command.as_str(),
                        "set_model" | "set_thinking_level"
                    ) =>
            {
                let message = response
                    .error
                    .clone()
                    .unwrap_or_else(|| format!("Pi rejected {}", response.command));
                if let Some(mut bridge) = session.response.take() {
                    bridge.fail(message.clone());
                }
                session.state.status = CompassSessionStatus::Failed;
                session.state.last_error = Some(message);
            }
            CompassEvent::CommandResponse(response)
                if response.success && response.command == "set_model" =>
            {
                if let Some(data) = response.data.as_ref() {
                    if let Ok(model) = serde_json::from_value::<CompassModelInfo>(data.clone()) {
                        log::info!(
                            "Compass Pi session switched to {}/{}",
                            model.provider,
                            model.id
                        );
                    }
                }
            }
            CompassEvent::AssistantDelta { kind, delta, .. } => {
                if let Some(response) = &mut session.response {
                    match kind {
                        compass_core::AssistantDeltaKind::Text => {
                            response.append_text(delta.clone())
                        }
                        compass_core::AssistantDeltaKind::Thinking => {
                            response.append_reasoning(delta.clone())
                        }
                        compass_core::AssistantDeltaKind::ToolCall => {}
                    }
                }
            }
            CompassEvent::AgentSettled => request_session_stats = true,
            CompassEvent::CommandResponse(response) if response.command == "get_session_stats" => {
                let stats = response
                    .success
                    .then(|| response.data.clone())
                    .flatten()
                    .and_then(|data| decode_session_stats(data).ok());
                let context_window_usage = stats
                    .as_ref()
                    .and_then(|stats| stats.context_usage.as_ref())
                    .map(|usage| {
                        usage
                            .percent
                            .map_or(0.0, |percent| (percent / 100.0).clamp(0.0, 1.0))
                    });
                session.state.session_stats = stats;
                if let Some(mut bridge) = session.response.take() {
                    bridge.finish(context_window_usage);
                }
            }
            CompassEvent::MessageFinished(message) => {
                if let Some(error) = assistant_error(message) {
                    if let Some(mut response) = session.response.take() {
                        response.fail(error.clone());
                    }
                    session.state.status = CompassSessionStatus::Failed;
                    session.state.last_error = Some(error);
                } else if session.state.assistant_text.is_empty() {
                    if let Some(text) = assistant_text(message) {
                        if let Some(response) = &mut session.response {
                            response.append_text(text);
                        }
                    }
                }
            }
            _ => {}
        }
        session.state.apply(&event);
        let session_binding = match &event {
            CompassEvent::CommandResponse(response)
                if response.success && response.command == "get_state" =>
            {
                session.state.rpc_state.as_ref().and_then(|state| {
                    state
                        .session_file
                        .as_ref()
                        .map(|session_file| CompassSessionBinding {
                            session_file: PathBuf::from(session_file),
                            session_id: state.session_id.clone(),
                            working_directory: session.working_directory.clone(),
                        })
                })
            }
            _ => None,
        };
        if let Some(binding) = session_binding {
            self.record_session_binding(conversation_id, binding);
        }
        if request_session_stats {
            self.refresh_session_stats(conversation_id, generation, ctx);
        }
        ctx.emit(CompassSessionsEvent::Updated {
            conversation_id,
            event,
        });
        ctx.notify();
    }

    fn refresh_session_stats(
        &mut self,
        conversation_id: AIConversationId,
        generation: u64,
        ctx: &mut ModelContext<Self>,
    ) {
        let request_id = self.next_request_id("session-stats");
        let Some(session) = self
            .sessions
            .get(&conversation_id)
            .filter(|session| session.generation == generation)
        else {
            return;
        };
        let writer = Arc::clone(&session.writer);
        ctx.spawn(
            async move {
                writer
                    .lock()
                    .await
                    .get_session_stats(Some(request_id))
                    .await
                    .map_err(|error| error.to_string())
            },
            move |model, result, ctx| {
                if result.is_err() {
                    model.finish_response(conversation_id, generation, None, ctx);
                }
            },
        );
    }

    fn finish_response(
        &mut self,
        conversation_id: AIConversationId,
        generation: u64,
        context_window_usage: Option<f32>,
        ctx: &mut ModelContext<Self>,
    ) {
        let Some(session) = self
            .sessions
            .get_mut(&conversation_id)
            .filter(|session| session.generation == generation)
        else {
            return;
        };
        if let Some(mut response) = session.response.take() {
            response.finish(context_window_usage);
            ctx.notify();
        }
    }

    fn record_session_binding(
        &mut self,
        conversation_id: AIConversationId,
        binding: CompassSessionBinding,
    ) {
        let key = conversation_id.to_string();
        if self.session_bindings.get(&key) == Some(&binding) {
            return;
        }
        self.session_bindings.insert(key, binding);
        save_session_bindings(&self.session_bindings_path, &self.session_bindings);
    }

    fn fail_session(
        &mut self,
        conversation_id: AIConversationId,
        generation: u64,
        message: String,
        ctx: &mut ModelContext<Self>,
    ) {
        let Some(session) = self
            .sessions
            .get_mut(&conversation_id)
            .filter(|session| session.generation == generation)
        else {
            return;
        };
        if let Some(mut response) = session.response.take() {
            response.fail(message.clone());
        }
        session.state.status = CompassSessionStatus::Failed;
        session.state.last_error = Some(message.clone());
        // Pi emits `compaction_end` even when compaction fails or aborts, but a Pi process that
        // dies mid-compaction never sends it. Clear the indicator here so it cannot latch on.
        session.state.is_compacting = false;
        session.state.summarization_retry = None;
        ctx.emit(CompassSessionsEvent::Failed {
            conversation_id,
            message,
        });
        ctx.notify();
    }
}

impl CompassSessionState {
    /// Thinking levels for the session's current model, preferring Pi's own answer and falling
    /// back to the catalogue-metadata derivation when the installed Pi predates
    /// `get_available_thinking_levels`.
    pub(crate) fn thinking_levels(&self) -> Vec<ThinkingLevel> {
        if let Some(levels) = &self.available_thinking_levels {
            return levels.clone();
        }
        self.rpc_state
            .as_ref()
            .and_then(|state| state.model.as_ref())
            .map(CompassModelInfo::supported_thinking_levels)
            .unwrap_or_default()
    }

    /// Inserts or replaces a tool record, evicting the oldest once the retention cap is reached.
    fn record_tool(&mut self, call_id: &str, tool: CompassToolState) {
        if self.tools.insert(call_id.to_owned(), tool).is_none() {
            self.tool_order.push_back(call_id.to_owned());
            while self.tool_order.len() > MAX_RETAINED_TOOLS {
                if let Some(evicted) = self.tool_order.pop_front() {
                    self.tools.remove(&evicted);
                }
            }
        }
    }

    /// Returns the mutable record for `call_id`, creating a placeholder if Pi sent an update or
    /// result for a call whose start event was never seen (or has already been evicted).
    fn tool_entry(&mut self, call_id: &str, name: &str) -> &mut CompassToolState {
        if !self.tools.contains_key(call_id) {
            self.record_tool(
                call_id,
                CompassToolState {
                    name: name.to_owned(),
                    arguments: serde_json::Value::Null,
                    result: None,
                    is_error: false,
                },
            );
        }
        self.tools
            .entry(call_id.to_owned())
            .or_insert_with(|| CompassToolState {
                name: name.to_owned(),
                arguments: serde_json::Value::Null,
                result: None,
                is_error: false,
            })
    }

    fn apply(&mut self, event: &CompassEvent) {
        match event {
            CompassEvent::CommandResponse(response) if response.success => {
                let Some(data) = response.data.clone() else {
                    return;
                };
                match response.command.as_str() {
                    "get_available_models" => match decode_available_models(data) {
                        Ok(models) => self.available_models = models,
                        Err(error) => self.last_error = Some(error.to_string()),
                    },
                    "get_state" => match decode_rpc_state(data) {
                        Ok(state) => self.rpc_state = Some(state),
                        Err(error) => self.last_error = Some(error.to_string()),
                    },
                    "get_available_thinking_levels" => {
                        match decode_available_thinking_levels(data) {
                            Ok(levels) => self.available_thinking_levels = Some(levels),
                            Err(error) => self.last_error = Some(error.to_string()),
                        }
                    }
                    "set_model" => match serde_json::from_value::<CompassModelInfo>(data) {
                        Ok(model) => {
                            if let Some(state) = &mut self.rpc_state {
                                state.model = Some(model);
                            }
                            // Levels are model-specific; the cached answer no longer applies.
                            self.available_thinking_levels = None;
                        }
                        Err(error) => self.last_error = Some(error.to_string()),
                    },
                    "get_session_stats" => match decode_session_stats(data) {
                        Ok(stats) => self.session_stats = Some(stats),
                        Err(error) => self.last_error = Some(error.to_string()),
                    },
                    "get_tree" => self.session_tree = Some(data),
                    "get_fork_messages" => {
                        self.fork_messages = data
                            .get("messages")
                            .and_then(serde_json::Value::as_array)
                            .into_iter()
                            .flatten()
                            .filter_map(|message| {
                                Some((
                                    message.get("entryId")?.as_str()?.to_owned(),
                                    message.get("text")?.as_str()?.to_owned(),
                                ))
                            })
                            .collect();
                    }
                    _ => {}
                }
            }
            CompassEvent::CommandResponse(response) => {
                self.last_error = response.error.clone();
            }
            CompassEvent::QueueChanged {
                steering,
                follow_up,
            } => {
                self.steering_queue.clone_from(steering);
                self.follow_up_queue.clone_from(follow_up);
            }
            CompassEvent::CompactionStarted => {
                self.is_compacting = true;
                self.summarization_retry = None;
            }
            CompassEvent::CompactionFinished => {
                self.is_compacting = false;
                self.summarization_retry = None;
            }
            CompassEvent::SummarizationRetryScheduled {
                attempt,
                max_attempts,
                error_message,
            } => {
                self.summarization_retry = Some(CompassSummarizationRetry {
                    attempt: *attempt,
                    max_attempts: *max_attempts,
                    error_message: error_message.clone(),
                });
            }
            CompassEvent::SummarizationRetryAttemptStarted { .. } => {}
            CompassEvent::SummarizationRetryFinished => self.summarization_retry = None,
            CompassEvent::AgentStarted if self.status != CompassSessionStatus::Failed => {
                self.status = CompassSessionStatus::Running
            }
            CompassEvent::AgentSettled if self.status != CompassSessionStatus::Failed => {
                self.status = CompassSessionStatus::Settled
            }
            CompassEvent::AssistantDelta { kind, delta, .. } => match kind {
                compass_core::AssistantDeltaKind::Text => self.assistant_text.push_str(delta),
                compass_core::AssistantDeltaKind::Thinking => self.thinking_text.push_str(delta),
                compass_core::AssistantDeltaKind::ToolCall => {}
            },
            CompassEvent::ToolStarted {
                call_id,
                name,
                arguments,
            } => {
                self.record_tool(
                    call_id,
                    CompassToolState {
                        name: name.clone(),
                        arguments: arguments.clone(),
                        result: None,
                        is_error: false,
                    },
                );
            }
            CompassEvent::ToolUpdated {
                call_id,
                name,
                partial_result,
            } => {
                let tool = self.tool_entry(call_id, name);
                tool.result = Some(partial_result.clone());
            }
            CompassEvent::ToolFinished {
                call_id,
                name,
                result,
                is_error,
            } => {
                let tool = self.tool_entry(call_id, name);
                tool.result = Some(result.clone());
                tool.is_error = *is_error;
            }
            _ => {}
        }
    }
}

fn assistant_error(message: &serde_json::Value) -> Option<String> {
    (message.get("role")?.as_str()? == "assistant")
        .then(|| message.get("errorMessage")?.as_str().map(ToOwned::to_owned))
        .flatten()
}

fn assistant_text(message: &serde_json::Value) -> Option<String> {
    if message.get("role")?.as_str()? != "assistant" {
        return None;
    }
    let text = message
        .get("content")?
        .as_array()?
        .iter()
        .filter(|part| part.get("type").and_then(|value| value.as_str()) == Some("text"))
        .filter_map(|part| part.get("text").and_then(|value| value.as_str()))
        .collect::<String>();
    (!text.is_empty()).then_some(text)
}

fn load_session_bindings(path: &Path) -> HashMap<String, CompassSessionBinding> {
    fs::read(path)
        .ok()
        .and_then(|contents| serde_json::from_slice(&contents).ok())
        .unwrap_or_default()
}

fn load_model_sets(path: &Path) -> CompassModelSetsFile {
    fs::read(path)
        .ok()
        .and_then(|contents| serde_json::from_slice(&contents).ok())
        .unwrap_or_default()
}

fn save_model_sets(path: &Path, model_sets: &CompassModelSetsFile) {
    let result = (|| -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let contents = serde_json::to_vec_pretty(model_sets).map_err(|error| error.to_string())?;
        fs::write(path, contents).map_err(|error| error.to_string())
    })();
    if let Err(error) = result {
        log::warn!("Could not persist Compass model sets: {error}");
    }
}

fn resumable_session_file(
    binding: Option<&CompassSessionBinding>,
    working_directory: &Path,
) -> Option<PathBuf> {
    binding
        .filter(|binding| {
            binding.working_directory == working_directory && binding.session_file.is_file()
        })
        .map(|binding| binding.session_file.clone())
}

fn save_session_bindings(path: &Path, bindings: &HashMap<String, CompassSessionBinding>) {
    let result = (|| -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let contents = serde_json::to_vec_pretty(bindings).map_err(|error| error.to_string())?;
        fs::write(path, contents).map_err(|error| error.to_string())
    })();
    if let Err(error) = result {
        log::warn!("Could not persist Compass session bindings: {error}");
    }
}

async fn fetch_pi_package_catalog(
    query: Option<String>,
) -> Result<(Vec<CompassPackageInfo>, Option<usize>), String> {
    let url = query.map_or_else(
        || "https://pi.dev/packages?sort=downloads".to_owned(),
        |query| {
            let query: String = url::form_urlencoded::byte_serialize(query.as_bytes()).collect();
            format!("https://pi.dev/packages?name={query}&sort=downloads")
        },
    );
    let response = http_client::Client::new()
        .get(url)
        .send()
        .await
        .map_err(|error| format!("Could not reach pi.dev: {error}"))?;
    if !response.status().is_success() {
        return Err(format!(
            "pi.dev returned HTTP {} while loading packages",
            response.status()
        ));
    }
    let html = response
        .text()
        .await
        .map_err(|error| format!("Could not read pi.dev's package catalog: {error}"))?;
    parse_pi_package_catalog(&html)
}

fn parse_pi_package_catalog(
    html: &str,
) -> Result<(Vec<CompassPackageInfo>, Option<usize>), String> {
    static ARTICLE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r#"(?s)<article\b(?P<attrs>[^>]*\bdata-package-card="true"[^>]*)>(?P<body>.*?)</article>"#,
        )
        .expect("valid package article regex")
    });
    static ATTRIBUTE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"([\w:-]+)="([^"]*)""#).expect("valid HTML attribute regex"));
    static DESCRIPTION: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?s)<p class="packages-desc">(.*?)</p>"#)
            .expect("valid package description regex")
    });
    static META: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?s)<div class="packages-meta">(.*?)</div>"#)
            .expect("valid package metadata regex")
    });
    static SPAN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"(?s)<span[^>]*>(.*?)</span>"#).expect("valid span regex"));
    static TOTAL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"packages-count">\s*\d+-\d+\s*/\s*(\d+)"#).expect("valid package total regex")
    });

    let mut packages = Vec::new();
    for article in ARTICLE.captures_iter(html) {
        let attrs = ATTRIBUTE
            .captures_iter(&article["attrs"])
            .map(|capture| (capture[1].to_owned(), decode_html(&capture[2])))
            .collect::<HashMap<_, _>>();
        let Some(name) = attrs.get("data-package-name").cloned() else {
            continue;
        };
        let body = &article["body"];
        let description = DESCRIPTION
            .captures(body)
            .map(|capture| clean_html(&capture[1]))
            .unwrap_or_default();
        let metadata = META
            .captures(body)
            .map(|capture| {
                SPAN.captures_iter(&capture[1])
                    .map(|span| clean_html(&span[1]))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        packages.push(CompassPackageInfo {
            name,
            description,
            author: metadata.first().cloned().unwrap_or_default(),
            downloads: metadata.get(1).cloned().unwrap_or_default(),
            age: metadata.get(2).cloned().unwrap_or_default(),
            package_type: attrs
                .get("data-package-types")
                .filter(|value| !value.is_empty())
                .cloned()
                .unwrap_or_else(|| "package".to_owned()),
        });
    }
    if packages.is_empty() {
        return Err("pi.dev returned no package cards".to_owned());
    }
    let total = TOTAL
        .captures(html)
        .and_then(|capture| capture[1].parse().ok());
    Ok((packages, total))
}

fn clean_html(value: &str) -> String {
    static TAG: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"(?s)<[^>]+>"#).expect("valid HTML tag regex"));
    decode_html(TAG.replace_all(value, "").trim())
}

fn decode_html(value: &str) -> String {
    static ENTITY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"&(#x[0-9a-fA-F]+|#[0-9]+|amp|lt|gt|quot|apos|#39);"#)
            .expect("valid HTML entity regex")
    });
    ENTITY
        .replace_all(value, |capture: &regex::Captures<'_>| {
            let entity = &capture[1];
            match entity {
                "amp" => "&".to_owned(),
                "lt" => "<".to_owned(),
                "gt" => ">".to_owned(),
                "quot" => "\"".to_owned(),
                "apos" | "#39" => "'".to_owned(),
                _ => entity
                    .strip_prefix("#x")
                    .and_then(|number| u32::from_str_radix(number, 16).ok())
                    .or_else(|| entity.strip_prefix('#')?.parse().ok())
                    .and_then(char::from_u32)
                    .map(|character| character.to_string())
                    .unwrap_or_else(|| capture[0].to_owned()),
            }
        })
        .into_owned()
}

/// Longest stderr tail retained per session, in bytes.
const MAX_STDERR_TAIL_BYTES: usize = 8 * 1024;

/// Continuously drains Pi's stderr, keeping a bounded tail for diagnostics.
///
/// Draining is not optional. Pi is spawned with stderr piped, and an unread pipe fills at the OS
/// buffer limit, at which point Pi blocks on its next stderr write and stops serving stdout. The
/// session then goes silent with no error, which reads as a spontaneous disconnect.
fn spawn_stderr_drain(
    stderr: Option<pi_rpc::ChildStderr>,
    tail: Arc<parking_lot::Mutex<String>>,
    ctx: &mut ModelContext<CompassSessionsModel>,
) -> BackgroundTask {
    ctx.background_executor().spawn(async move {
        let Some(mut stderr) = stderr else {
            return;
        };
        let mut buffer = [0_u8; 4 * 1024];
        loop {
            match futures_lite::io::AsyncReadExt::read(&mut stderr, &mut buffer).await {
                Ok(0) | Err(_) => break,
                Ok(bytes_read) => {
                    let chunk = String::from_utf8_lossy(&buffer[..bytes_read]);
                    for line in chunk.lines().filter(|line| !line.trim().is_empty()) {
                        log::debug!("Pi stderr: {line}");
                    }
                    let mut tail = tail.lock();
                    tail.push_str(&chunk);
                    if tail.len() > MAX_STDERR_TAIL_BYTES {
                        // Keep the most recent output, trimmed to a character boundary.
                        let cut = tail.len() - MAX_STDERR_TAIL_BYTES;
                        let cut = (cut..tail.len())
                            .find(|index| tail.is_char_boundary(*index))
                            .unwrap_or(tail.len());
                        let trimmed = tail[cut..].to_owned();
                        *tail = trimmed;
                    }
                }
            }
        }
    })
}

fn spawn_reader(
    conversation_id: AIConversationId,
    generation: u64,
    mut reader: CompassReader,
    ctx: &mut ModelContext<CompassSessionsModel>,
) -> BackgroundTask {
    let spawner = ctx.spawner();
    ctx.background_executor().spawn(async move {
        loop {
            match reader.next_event().await {
                Ok(Some(event)) => {
                    if spawner
                        .spawn(move |model, ctx| {
                            model.apply_event(conversation_id, generation, event, ctx);
                        })
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
                Ok(None) => {
                    let _ = spawner
                        .spawn(move |model, ctx| {
                            let message = model.describe_session_exit(conversation_id);
                            model.fail_session(conversation_id, generation, message, ctx);
                        })
                        .await;
                    break;
                }
                Err(error) => {
                    let message = error.to_string();
                    let _ = spawner
                        .spawn(move |model, ctx| {
                            model.fail_session(conversation_id, generation, message, ctx);
                        })
                        .await;
                    break;
                }
            }
        }
    })
}

#[cfg(test)]
#[path = "model_tests.rs"]
mod tests;
