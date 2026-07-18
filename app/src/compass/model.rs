use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use compass_core::{
    decode_available_models, decode_rpc_state, decode_session_stats, CompassCommandInfo,
    CompassEvent, CompassModelInfo, CompassReader, CompassRpcState, CompassWriter,
};
use futures::lock::Mutex;
use pi_rpc::{RequestId, ThinkingLevel};
use regex::Regex;
use serde::{Deserialize, Serialize};
use warpui::r#async::executor::BackgroundTask;
use warpui::{Entity, ModelContext, SingletonEntity};

use crate::ai::agent::{api, conversation::AIConversationId};
#[cfg(feature = "local_tty")]
use crate::terminal::local_shell::LocalShellState;

use super::response::{CompassResponseBridge, CompassResponseStart};
use super::runtime::{
    CompassProviderConfig, CompassRuntime, CompassRuntimeStatus, CompassSearchBackendConfig,
    CompassStoredSession, delete_stored_session, load_search_backend_configs, model_key,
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

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CompassSessionState {
    pub status: CompassSessionStatus,
    pub assistant_text: String,
    pub thinking_text: String,
    pub tools: HashMap<String, CompassToolState>,
    pub last_error: Option<String>,
    pub available_models: Vec<CompassModelInfo>,
    pub rpc_state: Option<CompassRpcState>,
}

impl Default for CompassSessionState {
    fn default() -> Self {
        Self {
            status: CompassSessionStatus::Idle,
            assistant_text: String::new(),
            thinking_text: String::new(),
            tools: HashMap::new(),
            last_error: None,
            available_models: Vec::new(),
            rpc_state: None,
        }
    }
}

struct ManagedCompassSession {
    generation: u64,
    working_directory: PathBuf,
    process: pi_rpc::PiProcess,
    writer: Arc<Mutex<CompassWriter>>,
    reader_task: BackgroundTask,
    state: CompassSessionState,
    response: Option<CompassResponseBridge>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
struct CompassSessionBinding {
    session_file: PathBuf,
    session_id: String,
    working_directory: PathBuf,
}

#[derive(Clone, Debug)]
pub(crate) enum CompassSessionsEvent {
    CatalogUpdated,
    RuntimeStatusUpdated,
    CommandsUpdated,
    PackagesUpdated,
    StoredSessionsUpdated,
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
        let path_future =
            futures::FutureExt::boxed(futures::future::ready(None::<Option<String>>));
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
                ctx.notify();
            },
        );
        ctx.notify();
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

    pub(crate) fn selected_model(&self) -> Option<&CompassModelInfo> {
        self.selected_model.as_ref()
    }

    pub(crate) fn selected_thinking_level(&self) -> Option<ThinkingLevel> {
        self.selected_thinking_level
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
        if self.package_catalog_loading {
            return;
        }
        self.package_catalog_loading = true;
        self.package_catalog_error = None;
        ctx.spawn(fetch_pi_package_catalog(), |model, result, ctx| {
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
                        let thinking_level = thinking_level
                            .and_then(|level| selected.clamp_thinking_level(level));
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
                        model.selected_thinking_level = snapshot.selected_model.as_ref().and_then(
                            |selected| {
                                snapshot
                                    .thinking_level
                                    .and_then(|level| selected.clamp_thinking_level(level))
                            },
                        );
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

    fn start_session(
        &mut self,
        conversation_id: AIConversationId,
        working_directory: &Path,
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
        let session = self
            .runtime
            .launch(working_directory, session_file.as_deref())
            .map_err(|error| error.to_string())?;
        let (process, writer, reader) = session.into_parts();
        let generation = self.next_generation;
        self.next_generation = self.next_generation.saturating_add(1);
        let writer = Arc::new(Mutex::new(writer));
        let reader_task = spawn_reader(conversation_id, generation, reader, ctx);

        self.sessions.insert(
            conversation_id,
            ManagedCompassSession {
                generation,
                working_directory: working_directory.to_path_buf(),
                process,
                writer,
                reader_task,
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
        if !self.sessions.contains_key(&conversation_id) {
            self.start_session(conversation_id, working_directory, ctx)?;
        }
        let model_request_id = self.next_request_id("prompt-model");
        let thinking_request_id = self.next_request_id("prompt-thinking");
        let request_id = self.next_request_id("prompt");
        let selected_model = self
            .selected_model
            .as_ref()
            .map(|model| (model.provider.clone(), model.id.clone()));
        let selected_thinking_level = self.selected_thinking_level;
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
            .filter(|binding| {
                binding.session_file.is_file() && binding.working_directory.is_dir()
            })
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
                    && matches!(response.command.as_str(), "set_model" | "set_thinking_level") =>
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
                    if let Ok(model) =
                        serde_json::from_value::<CompassModelInfo>(data.clone())
                    {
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
                let context_window_usage = response
                    .success
                    .then(|| response.data.clone())
                    .flatten()
                    .and_then(|data| decode_session_stats(data).ok())
                    .and_then(|stats| stats.context_usage)
                    .map(|usage| {
                        usage
                            .percent
                            .map_or(0.0, |percent| (percent / 100.0).clamp(0.0, 1.0))
                    });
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
        ctx.emit(CompassSessionsEvent::Failed {
            conversation_id,
            message,
        });
        ctx.notify();
    }
}

impl CompassSessionState {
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
                    "set_model" => match serde_json::from_value::<CompassModelInfo>(data) {
                        Ok(model) => {
                            if let Some(state) = &mut self.rpc_state {
                                state.model = Some(model);
                            }
                        }
                        Err(error) => self.last_error = Some(error.to_string()),
                    },
                    _ => {}
                }
            }
            CompassEvent::CommandResponse(response) => {
                self.last_error = response.error.clone();
            }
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
                self.tools.insert(
                    call_id.clone(),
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
                let tool = self
                    .tools
                    .entry(call_id.clone())
                    .or_insert_with(|| CompassToolState {
                        name: name.clone(),
                        arguments: serde_json::Value::Null,
                        result: None,
                        is_error: false,
                    });
                tool.result = Some(partial_result.clone());
            }
            CompassEvent::ToolFinished {
                call_id,
                name,
                result,
                is_error,
            } => {
                let tool = self
                    .tools
                    .entry(call_id.clone())
                    .or_insert_with(|| CompassToolState {
                        name: name.clone(),
                        arguments: serde_json::Value::Null,
                        result: None,
                        is_error: false,
                    });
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

async fn fetch_pi_package_catalog() -> Result<(Vec<CompassPackageInfo>, Option<usize>), String> {
    let response = http_client::Client::new()
        .get("https://pi.dev/packages?sort=downloads")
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
                            model.fail_session(
                                conversation_id,
                                generation,
                                "Pi RPC process exited".to_owned(),
                                ctx,
                            );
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
