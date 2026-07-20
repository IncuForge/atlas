use std::collections::{HashMap, HashSet};
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use compass_core::{
    decode_available_models, decode_commands, decode_rpc_state, CompassCommandInfo, CompassEvent,
    CompassModelInfo, CompassSession,
};
use pi_rpc::{
    PiCompatibility, PiLaunchOptions, PiRuntimeProbe, ProcessError, RequestId, ThinkingLevel,
};

use crate::util::path::resolve_executable_in_path;

const PI_BINARY_ENVIRONMENT_VARIABLE: &str = "ATLAS_PI_BINARY";
const PI_PROBE_TIMEOUT: Duration = Duration::from_secs(10);
const PI_RPC_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CompassRuntime {
    pi_binary: PathBuf,
    path_env: Option<OsString>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum CompassRuntimeStatus {
    Ready(PiRuntimeProbe),
    UpgradeRequired(PiRuntimeProbe),
    NewerUntested(PiRuntimeProbe),
    Unavailable(String),
}

pub(crate) struct CompassCatalogSnapshot {
    pub models: Vec<CompassModelInfo>,
    pub available_models: HashSet<String>,
    pub selected_model: Option<CompassModelInfo>,
    pub thinking_level: Option<ThinkingLevel>,
    pub provider_configs: HashMap<String, CompassProviderConfig>,
    pub warning: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CompassStoredSession {
    pub path: PathBuf,
    pub id: String,
    pub working_directory: PathBuf,
    pub name: Option<String>,
    pub first_message: String,
    pub message_count: usize,
    pub modified: SystemTime,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct CompassProviderConfig {
    pub base_url: Option<String>,
    pub api_key_configured: bool,
    pub oauth_configured: bool,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct CompassSearchBackendConfig {
    pub enabled: bool,
    pub credential_configured: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CompassMcpServerConfig {
    pub name: String,
    pub summary: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct CompassLaunchPolicy {
    pub provider: Option<String>,
    pub model: Option<String>,
    pub web_search_enabled: bool,
    /// `None` preserves Pi's normal MCP behavior; `Some` restricts Pi to these servers.
    pub mcp_servers: Option<Vec<String>>,
    /// `None` preserves Pi's normal skill discovery; `Some` loads only these skill paths.
    pub skill_paths: Option<Vec<PathBuf>>,
}

impl Default for CompassRuntime {
    fn default() -> Self {
        Self::from_environment()
    }
}

impl CompassRuntime {
    pub(crate) fn from_environment() -> Self {
        let pi_binary = env::var_os(PI_BINARY_ENVIRONMENT_VARIABLE)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("pi"));
        Self {
            pi_binary,
            path_env: env::var_os("PATH"),
        }
    }

    #[cfg(test)]
    pub(crate) fn with_binary(pi_binary: impl Into<PathBuf>) -> Self {
        Self {
            pi_binary: pi_binary.into(),
            path_env: None,
        }
    }

    pub(crate) fn with_search_path(mut self, path_env: Option<String>) -> Self {
        self.path_env = path_env.map(OsString::from).or_else(|| env::var_os("PATH"));
        if is_bare_command(&self.pi_binary) {
            if let Some(path) = self.path_env.as_deref() {
                if let Some(binary) =
                    resolve_executable_in_path(self.pi_binary.to_string_lossy().as_ref(), path)
                {
                    self.pi_binary = binary.into_owned();
                }
            }
        }
        self
    }

    pub(crate) fn pi_binary(&self) -> &Path {
        &self.pi_binary
    }

    pub(crate) async fn inspect(&self) -> CompassRuntimeStatus {
        match tokio::time::timeout(PI_PROBE_TIMEOUT, self.launch_options(None).probe()).await {
            Ok(Ok(probe)) => match probe.compatibility {
                PiCompatibility::RequiresUpgrade => CompassRuntimeStatus::UpgradeRequired(probe),
                PiCompatibility::Tested => CompassRuntimeStatus::Ready(probe),
                PiCompatibility::NewerUntested => CompassRuntimeStatus::NewerUntested(probe),
            },
            Ok(Err(error)) => CompassRuntimeStatus::Unavailable(runtime_setup_message(&error)),
            Err(_) => CompassRuntimeStatus::Unavailable(
                "Pi timed out while Atlas was checking its version".to_owned(),
            ),
        }
    }

    pub(crate) fn launch(
        &self,
        working_directory: &Path,
        session_file: Option<&Path>,
        model_scope: &[String],
        policy: &CompassLaunchPolicy,
    ) -> Result<CompassSession, ProcessError> {
        let mut options = self.launch_options(Some(working_directory));
        options.session_file = session_file.map(Path::to_path_buf);
        options.models = model_scope.to_vec();
        options.provider = policy.provider.clone();
        options.model = policy.model.clone();
        if !policy.web_search_enabled {
            options
                .excluded_tools
                .extend(["web_search".to_owned(), "web_read".to_owned()]);
        }
        if let Some(servers) = &policy.mcp_servers {
            options.excluded_tools.push("mcp".to_owned());
            options.environment.push((
                OsString::from("MCP_DIRECT_TOOLS"),
                OsString::from(if servers.is_empty() {
                    "__none__".to_owned()
                } else {
                    servers.join(",")
                }),
            ));
        }
        if let Some(skill_paths) = &policy.skill_paths {
            options.disable_skills = true;
            options.skills = skill_paths.clone();
        }
        CompassSession::launch(&options)
    }

    pub(crate) async fn load_model_catalog(&self) -> Result<CompassCatalogSnapshot, String> {
        let mut options = self.launch_options(None);
        options.persist_session = false;
        let session = CompassSession::launch(&options).map_err(|error| error.to_string())?;
        let (mut process, mut writer, mut reader) = session.into_parts();
        let result = tokio::time::timeout(PI_RPC_TIMEOUT, async {
            writer
                .get_available_models(Some(RequestId::new("atlas-catalog-models")))
                .await
                .map_err(|error| error.to_string())?;
            writer
                .get_state(Some(RequestId::new("atlas-catalog-state")))
                .await
                .map_err(|error| error.to_string())?;
            let mut models = None;
            let mut selected_model = None;
            let mut thinking_level = None;
            let mut state_loaded = false;
            loop {
                let event = reader
                    .next_event()
                    .await
                    .map_err(|error| error.to_string())?
                    .ok_or_else(|| "Pi exited before returning its model catalog".to_owned())?;
                let CompassEvent::CommandResponse(response) = event else {
                    continue;
                };
                if !response.success {
                    return Err(response
                        .error
                        .unwrap_or_else(|| format!("Pi RPC command {} failed", response.command)));
                }
                let data = response.data.ok_or_else(|| {
                    format!("Pi RPC command {} returned no data", response.command)
                })?;
                match response.command.as_str() {
                    "get_available_models" => {
                        models =
                            Some(decode_available_models(data).map_err(|error| error.to_string())?);
                    }
                    "get_state" => {
                        let state = decode_rpc_state(data).map_err(|error| error.to_string())?;
                        selected_model = state.model;
                        thinking_level = state.thinking_level.parse().ok();
                        state_loaded = true;
                    }
                    _ => continue,
                }
                if state_loaded {
                    if let Some(models) = models.take() {
                        let available_models = models
                            .iter()
                            .map(|model| model_key(&model.provider, &model.id))
                            .collect();
                        let (mut catalog, warning) = match self.load_builtin_models().await {
                            Ok(catalog) => (catalog, None),
                            Err(error) => (
                                Vec::new(),
                                Some(format!(
                                    "Atlas could only load configured Pi models: {error}"
                                )),
                            ),
                        };
                        let mut catalog_keys: HashSet<_> = catalog
                            .iter()
                            .map(|model| model_key(&model.provider, &model.id))
                            .collect();
                        for model in models {
                            if catalog_keys.insert(model_key(&model.provider, &model.id)) {
                                catalog.push(model);
                            }
                        }
                        return Ok(CompassCatalogSnapshot {
                            models: catalog,
                            available_models,
                            selected_model,
                            thinking_level,
                            provider_configs: load_provider_configs(),
                            warning,
                        });
                    }
                }
            }
        })
        .await
        .map_err(|_| "Pi timed out while loading its model catalog".to_owned())
        .and_then(|result| result);
        if let Err(error) = process.terminate() {
            log::debug!("Compass catalog Pi process already exited: {error}");
        }
        result
    }

    pub(crate) async fn load_commands(&self) -> Result<Vec<CompassCommandInfo>, String> {
        let mut options = self.launch_options(None);
        options.persist_session = false;
        let session = CompassSession::launch(&options).map_err(|error| error.to_string())?;
        let (mut process, mut writer, mut reader) = session.into_parts();
        let result = tokio::time::timeout(PI_RPC_TIMEOUT, async {
            writer
                .get_commands(Some(RequestId::new("atlas-commands")))
                .await
                .map_err(|error| error.to_string())?;
            loop {
                let event = reader
                    .next_event()
                    .await
                    .map_err(|error| error.to_string())?
                    .ok_or_else(|| "Pi exited before returning its commands".to_owned())?;
                let CompassEvent::CommandResponse(response) = event else {
                    continue;
                };
                if response.command != "get_commands" {
                    continue;
                }
                if !response.success {
                    return Err(response.error.unwrap_or_else(|| {
                        "Pi rejected the command inventory request".to_owned()
                    }));
                }
                let data = response
                    .data
                    .ok_or_else(|| "Pi returned an empty command inventory".to_owned())?;
                return decode_commands(data).map_err(|error| error.to_string());
            }
        })
        .await
        .map_err(|_| "Pi timed out while loading its commands".to_owned())
        .and_then(|result| result);
        if let Err(error) = process.terminate() {
            log::debug!("Compass command-inventory Pi process already exited: {error}");
        }
        result
    }

    pub(crate) async fn load_stored_sessions(&self) -> Result<Vec<CompassStoredSession>, String> {
        tokio::task::spawn_blocking(load_stored_sessions)
            .await
            .map_err(|error| error.to_string())?
    }

    pub(crate) async fn set_default_model(
        &self,
        provider: String,
        model_id: String,
    ) -> Result<(CompassModelInfo, Option<ThinkingLevel>), String> {
        let mut options = self.launch_options(None);
        options.persist_session = false;
        let session = CompassSession::launch(&options).map_err(|error| error.to_string())?;
        let (mut process, mut writer, mut reader) = session.into_parts();
        let result = async {
            writer
                .set_model(
                    Some(RequestId::new("atlas-set-default-model")),
                    provider,
                    model_id,
                )
                .await
                .map_err(|error| error.to_string())?;
            let mut selected_model = None;
            loop {
                let event = reader
                    .next_event()
                    .await
                    .map_err(|error| error.to_string())?
                    .ok_or_else(|| "Pi exited before confirming the selected model".to_owned())?;
                let CompassEvent::CommandResponse(response) = event else {
                    continue;
                };
                if !response.success {
                    return Err(response
                        .error
                        .unwrap_or_else(|| format!("Pi rejected {}", response.command)));
                }
                match response.command.as_str() {
                    "set_model" => {
                        let data = response.data.ok_or_else(|| {
                            "Pi returned an empty model selection response".to_owned()
                        })?;
                        selected_model =
                            Some(serde_json::from_value(data).map_err(|error| error.to_string())?);
                        writer
                            .get_state(Some(RequestId::new("atlas-model-thinking-state")))
                            .await
                            .map_err(|error| error.to_string())?;
                    }
                    "get_state" => {
                        let Some(selected_model) = selected_model.take() else {
                            continue;
                        };
                        let data = response.data.ok_or_else(|| {
                            "Pi returned an empty state after selecting the model".to_owned()
                        })?;
                        let state = decode_rpc_state(data).map_err(|error| error.to_string())?;
                        return Ok((selected_model, state.thinking_level.parse().ok()));
                    }
                    _ => continue,
                }
            }
        }
        .await;
        if let Err(error) = process.terminate() {
            log::debug!("Compass model-selection Pi process already exited: {error}");
        }
        result
    }

    pub(crate) async fn set_default_thinking_level(
        &self,
        level: ThinkingLevel,
    ) -> Result<(), String> {
        let mut options = self.launch_options(None);
        options.persist_session = false;
        let session = CompassSession::launch(&options).map_err(|error| error.to_string())?;
        let (mut process, mut writer, mut reader) = session.into_parts();
        let result = async {
            writer
                .set_thinking_level(
                    Some(RequestId::new("atlas-set-default-thinking-level")),
                    level,
                )
                .await
                .map_err(|error| error.to_string())?;
            loop {
                let event = reader
                    .next_event()
                    .await
                    .map_err(|error| error.to_string())?
                    .ok_or_else(|| "Pi exited before confirming the thinking level".to_owned())?;
                let CompassEvent::CommandResponse(response) = event else {
                    continue;
                };
                if response.command != "set_thinking_level" {
                    continue;
                }
                return if response.success {
                    Ok(())
                } else {
                    Err(response
                        .error
                        .unwrap_or_else(|| "Pi rejected the selected thinking level".to_owned()))
                };
            }
        }
        .await;
        if let Err(error) = process.terminate() {
            log::debug!("Compass thinking-level Pi process already exited: {error}");
        }
        result
    }

    pub(crate) async fn install_package(&self, source: String) -> Result<String, String> {
        let mut command = command::r#async::Command::new(&self.pi_binary);
        command.arg("install").arg(&source);
        if let Some(path) = &self.path_env {
            command.env("PATH", path);
        }
        let output = command
            .output()
            .await
            .map_err(|error| format!("Could not start Pi package installer: {error}"))?;
        if !output.status.success() {
            let error = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            return Err(if error.is_empty() {
                format!("Pi could not install {source}")
            } else {
                error
            });
        }
        Ok(format!("Installed {source}"))
    }

    pub(crate) async fn save_provider_config(
        &self,
        provider: String,
        base_url: String,
        api_key: String,
    ) -> Result<String, String> {
        save_provider_config(&provider, base_url.trim(), api_key.trim())?;
        Ok(format!("Saved {provider}"))
    }

    pub(crate) async fn save_custom_provider(
        &self,
        provider: String,
        api: String,
        base_url: String,
        api_key: String,
        model_ids: Vec<String>,
    ) -> Result<String, String> {
        save_custom_provider(
            provider.trim(),
            api.trim(),
            base_url.trim(),
            api_key.trim(),
            &model_ids,
        )?;
        Ok(format!("Added custom provider {}", provider.trim()))
    }

    pub(crate) async fn save_mcp_server(
        &self,
        name: String,
        command: String,
        args: Vec<String>,
        url: String,
    ) -> Result<String, String> {
        save_mcp_server(name.trim(), command.trim(), &args, url.trim())?;
        Ok(format!("Saved MCP server {}", name.trim()))
    }

    pub(crate) async fn delete_mcp_server(&self, name: String) -> Result<String, String> {
        delete_mcp_server(name.trim())?;
        Ok(format!("Removed MCP server {}", name.trim()))
    }

    pub(crate) async fn save_search_backend_config(
        &self,
        backend: String,
        credential_field: Option<String>,
        credential: String,
    ) -> Result<String, String> {
        save_search_backend_config(&backend, credential_field.as_deref(), credential.trim())?;
        Ok(format!("Enabled {backend}"))
    }

    pub(crate) async fn check_provider_health(
        &self,
        provider: String,
        model_id: String,
    ) -> Result<String, String> {
        let mut command = command::r#async::Command::new(&self.pi_binary);
        command
            .arg("--print")
            .arg("--no-session")
            .arg("--no-approve")
            .arg("--provider")
            .arg(&provider)
            .arg("--model")
            .arg(&model_id)
            .arg("Reply with OK.");
        if let Some(path) = &self.path_env {
            command.env("PATH", path);
        }
        let output = command
            .output()
            .await
            .map_err(|error| format!("Could not start Pi: {error}"))?;
        if output.status.success() {
            Ok(format!("{provider} is healthy"))
        } else {
            let error = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            Err(if error.is_empty() {
                format!("{provider} health check failed")
            } else {
                error
            })
        }
    }

    async fn load_builtin_models(&self) -> Result<Vec<CompassModelInfo>, String> {
        let launcher = self
            .resolve_executable(&self.pi_binary)
            .ok_or_else(|| "Could not locate the installed Pi executable".to_owned())?;
        let node = self
            .resolve_executable(Path::new("node"))
            .unwrap_or_else(|| PathBuf::from("node"));
        let package_root = pi_package_root(&launcher)?;
        let catalog = package_root.join("node_modules/@earendil-works/pi-ai/dist/providers/all.js");
        if !catalog.is_file() {
            return Err("This Pi installation does not expose its built-in catalog".to_owned());
        }
        let catalog_url = module_url_for_path(&catalog)?;
        let script = "const m=await import(process.argv[1]);console.log(JSON.stringify(m.getBuiltinProviders().flatMap(p=>m.getBuiltinModels(p))))";
        let mut command = command::r#async::Command::new(node);
        command
            .arg("--input-type=module")
            .arg("-e")
            .arg(script)
            .arg(catalog_url);
        if let Some(path) = &self.path_env {
            command.env("PATH", path);
        }
        let output = command
            .output()
            .await
            .map_err(|error| format!("Could not read Pi's built-in catalog: {error}"))?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
        }
        serde_json::from_slice(&output.stdout).map_err(|error| error.to_string())
    }

    fn launch_options(&self, working_directory: Option<&Path>) -> PiLaunchOptions {
        PiLaunchOptions {
            binary: self.pi_binary.clone(),
            path_env: self.path_env.clone(),
            working_directory: working_directory.map(Path::to_path_buf),
            ..PiLaunchOptions::default()
        }
    }

    fn resolve_executable(&self, binary: &Path) -> Option<PathBuf> {
        if !is_bare_command(binary) {
            return binary.is_file().then(|| binary.to_path_buf());
        }
        self.path_env.as_deref().and_then(|path| {
            resolve_executable_in_path(binary.to_string_lossy().as_ref(), path)
                .map(|binary| binary.into_owned())
        })
    }
}

fn module_url_for_path(path: &Path) -> Result<String, String> {
    url::Url::from_file_path(path)
        .map(String::from)
        .map_err(|_| format!("Could not convert {} to a file URL", path.display()))
}

pub(crate) fn model_key(provider: &str, model_id: &str) -> String {
    format!("{provider}/{model_id}")
}

fn is_bare_command(binary: &Path) -> bool {
    binary
        .parent()
        .is_none_or(|parent| parent.as_os_str().is_empty())
}

fn pi_package_root(launcher: &Path) -> Result<PathBuf, String> {
    #[cfg(windows)]
    if launcher
        .extension()
        .and_then(std::ffi::OsStr::to_str)
        .is_some_and(|extension| {
            extension.eq_ignore_ascii_case("cmd")
                || extension.eq_ignore_ascii_case("bat")
                || extension.eq_ignore_ascii_case("ps1")
        })
    {
        return launcher
            .parent()
            .map(|directory| directory.join("node_modules/@earendil-works/pi-coding-agent"))
            .filter(|directory| directory.is_dir())
            .ok_or_else(|| "Could not locate Pi's package directory".to_owned());
    }

    let executable = fs::canonicalize(launcher).map_err(|error| error.to_string())?;
    executable
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .ok_or_else(|| "Could not locate Pi's package directory".to_owned())
}

pub(crate) fn agent_dir() -> PathBuf {
    env::var_os("PI_CODING_AGENT_DIR")
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|home| home.join(".pi/agent")))
        .unwrap_or_else(|| PathBuf::from(".pi/agent"))
}

fn session_root() -> PathBuf {
    env::var_os("PI_CODING_AGENT_SESSION_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| agent_dir().join("sessions"))
}

pub(crate) fn delete_stored_session(path: &Path) -> Result<(), String> {
    delete_session_file_within(path, &session_root())
}

fn delete_session_file_within(path: &Path, root: &Path) -> Result<(), String> {
    if !path.exists() {
        return Ok(());
    }
    let root = fs::canonicalize(root).map_err(|error| error.to_string())?;
    let path = fs::canonicalize(path).map_err(|error| error.to_string())?;
    if !path.starts_with(&root) {
        return Err(
            "Compass refused to delete a session outside Pi's session directory".to_owned(),
        );
    }
    fs::remove_file(&path)
        .map_err(|error| format!("Could not delete Pi session {}: {error}", path.display()))
}

fn load_stored_sessions() -> Result<Vec<CompassStoredSession>, String> {
    let root = session_root();
    if !root.exists() {
        return Ok(Vec::new());
    }

    let mut candidates = Vec::new();
    collect_session_files(&root, &mut candidates)?;
    candidates.sort_by_key(|(_, modified)| std::cmp::Reverse(*modified));

    Ok(candidates
        .into_iter()
        .take(100)
        .filter_map(|(path, modified)| parse_stored_session(path, modified))
        .collect())
}

fn collect_session_files(
    directory: &Path,
    files: &mut Vec<(PathBuf, SystemTime)>,
) -> Result<(), String> {
    for entry in fs::read_dir(directory).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        let file_type = entry.file_type().map_err(|error| error.to_string())?;
        if file_type.is_dir() {
            collect_session_files(&path, files)?;
        } else if path
            .extension()
            .is_some_and(|extension| extension == "jsonl")
        {
            let modified = entry
                .metadata()
                .and_then(|metadata| metadata.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            files.push((path, modified));
        }
    }
    Ok(())
}

fn parse_stored_session(path: PathBuf, modified: SystemTime) -> Option<CompassStoredSession> {
    let file = fs::File::open(&path).ok()?;
    let mut lines = BufReader::new(file).lines();
    let header: serde_json::Value = serde_json::from_str(&lines.next()?.ok()?).ok()?;
    if header.get("type")?.as_str()? != "session" {
        return None;
    }

    let id = header.get("id")?.as_str()?.to_owned();
    let working_directory = PathBuf::from(header.get("cwd")?.as_str()?);
    let mut name = None;
    let mut first_message = None;
    let mut message_count = 0;
    for line in lines.map_while(Result::ok) {
        let Ok(entry) = serde_json::from_str::<serde_json::Value>(&line) else {
            continue;
        };
        match entry.get("type").and_then(serde_json::Value::as_str) {
            Some("session_info") => {
                name = entry
                    .get("name")
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                    .map(str::to_owned);
            }
            Some("message") => {
                message_count += 1;
                if first_message.is_none()
                    && entry
                        .pointer("/message/role")
                        .and_then(serde_json::Value::as_str)
                        == Some("user")
                {
                    first_message = session_message_text(entry.pointer("/message/content"));
                }
            }
            _ => {}
        }
    }

    Some(CompassStoredSession {
        path,
        id,
        working_directory,
        name,
        first_message: first_message.unwrap_or_else(|| "No messages yet".to_owned()),
        message_count,
        modified,
    })
}

fn session_message_text(content: Option<&serde_json::Value>) -> Option<String> {
    let content = content?;
    if let Some(text) = content.as_str() {
        return Some(text.to_owned());
    }
    let text = content
        .as_array()?
        .iter()
        .filter(|part| part.get("type").and_then(serde_json::Value::as_str) == Some("text"))
        .filter_map(|part| part.get("text").and_then(serde_json::Value::as_str))
        .collect::<Vec<_>>()
        .join(" ");
    (!text.is_empty()).then_some(text)
}

fn read_json(path: &Path) -> serde_json::Value {
    fs::read(path)
        .ok()
        .and_then(|contents| serde_json::from_slice(&contents).ok())
        .unwrap_or_else(|| serde_json::json!({}))
}

fn load_provider_configs() -> HashMap<String, CompassProviderConfig> {
    let directory = agent_dir();
    let auth = read_json(&directory.join("auth.json"));
    let models = read_json(&directory.join("models.json"));
    let mut configs = HashMap::new();
    if let Some(providers) = models.get("providers").and_then(|value| value.as_object()) {
        for (provider, config) in providers {
            configs
                .entry(provider.clone())
                .or_insert_with(CompassProviderConfig::default)
                .base_url = config
                .get("baseUrl")
                .and_then(|value| value.as_str())
                .map(str::to_owned);
        }
    }
    if let Some(credentials) = auth.as_object() {
        for (provider, credential) in credentials {
            let config = configs
                .entry(provider.clone())
                .or_insert_with(CompassProviderConfig::default);
            if credential.get("type").and_then(serde_json::Value::as_str) == Some("oauth") {
                config.oauth_configured = true;
            } else {
                config.api_key_configured = true;
            }
        }
    }
    configs
}

pub(crate) fn load_search_backend_configs() -> HashMap<String, CompassSearchBackendConfig> {
    let search = read_json(&agent_dir().join("extensions/search.json"));
    search
        .get("backends")
        .and_then(serde_json::Value::as_object)
        .map(|backends| {
            backends
                .iter()
                .map(|(name, config)| {
                    let enabled = config
                        .get("enabled")
                        .and_then(serde_json::Value::as_bool)
                        .unwrap_or(false);
                    let credential_configured = config
                        .get("apiKey")
                        .or_else(|| config.get("instanceUrl"))
                        .and_then(serde_json::Value::as_str)
                        .is_some_and(|value| !value.trim().is_empty());
                    (
                        name.clone(),
                        CompassSearchBackendConfig {
                            enabled,
                            credential_configured,
                        },
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn load_mcp_server_configs() -> Vec<CompassMcpServerConfig> {
    let config = read_json(&agent_dir().join("mcp.json"));
    let mut servers = config
        .get("mcpServers")
        .or_else(|| config.get("mcp-servers"))
        .and_then(serde_json::Value::as_object)
        .map(|servers| {
            servers
                .iter()
                .map(|(name, config)| {
                    let summary = config
                        .get("url")
                        .and_then(serde_json::Value::as_str)
                        .map(|url| format!("HTTP · {url}"))
                        .or_else(|| {
                            config
                                .get("command")
                                .and_then(serde_json::Value::as_str)
                                .map(|command| {
                                    let args = config
                                        .get("args")
                                        .and_then(serde_json::Value::as_array)
                                        .into_iter()
                                        .flatten()
                                        .filter_map(serde_json::Value::as_str)
                                        .collect::<Vec<_>>()
                                        .join(" ");
                                    if args.is_empty() {
                                        format!("stdio · {command}")
                                    } else {
                                        format!("stdio · {command} {args}")
                                    }
                                })
                        })
                        .unwrap_or_else(|| "Custom MCP configuration".to_owned());
                    CompassMcpServerConfig {
                        name: name.clone(),
                        summary,
                    }
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    servers.sort_by(|left, right| left.name.cmp(&right.name));
    servers
}

fn save_search_backend_config(
    backend: &str,
    credential_field: Option<&str>,
    credential: &str,
) -> Result<(), String> {
    let directory = agent_dir().join("extensions");
    fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let path = directory.join("search.json");
    let mut search = read_json(&path);
    configure_search_backend(&mut search, backend, credential_field, credential)?;
    write_json(&path, &search)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn configure_search_backend(
    search: &mut serde_json::Value,
    backend: &str,
    credential_field: Option<&str>,
    credential: &str,
) -> Result<(), String> {
    let root = search
        .as_object_mut()
        .ok_or_else(|| "Pi search.json must contain a JSON object".to_owned())?;
    let backends = root
        .entry("backends")
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()
        .ok_or_else(|| "Pi search.json backends must contain a JSON object".to_owned())?;
    let config = backends
        .entry(backend)
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()
        .ok_or_else(|| format!("Pi search backend {backend} must contain a JSON object"))?;
    config.insert("enabled".to_owned(), serde_json::Value::Bool(true));
    if let Some(field) = credential_field.filter(|_| !credential.is_empty()) {
        config.insert(
            field.to_owned(),
            serde_json::Value::String(credential.to_owned()),
        );
    }
    Ok(())
}

fn save_provider_config(provider: &str, base_url: &str, api_key: &str) -> Result<(), String> {
    let directory = agent_dir();
    fs::create_dir_all(&directory).map_err(|error| error.to_string())?;

    let models_path = directory.join("models.json");
    let mut models = read_json(&models_path);
    let root = models
        .as_object_mut()
        .ok_or_else(|| "Pi models.json must contain a JSON object".to_owned())?;
    let providers = root
        .entry("providers")
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()
        .ok_or_else(|| "Pi models.json providers must contain a JSON object".to_owned())?;
    if base_url.is_empty() {
        if let Some(config) = providers
            .get_mut(provider)
            .and_then(|value| value.as_object_mut())
        {
            config.remove("baseUrl");
            if config.is_empty() {
                providers.remove(provider);
            }
        }
    } else {
        providers
            .entry(provider)
            .or_insert_with(|| serde_json::json!({}))
            .as_object_mut()
            .ok_or_else(|| format!("Pi provider {provider} must contain a JSON object"))?
            .insert(
                "baseUrl".to_owned(),
                serde_json::Value::String(base_url.to_owned()),
            );
    }
    write_json(&models_path, &models)?;

    if !api_key.is_empty() {
        let auth_path = directory.join("auth.json");
        let mut auth = read_json(&auth_path);
        auth.as_object_mut()
            .ok_or_else(|| "Pi auth.json must contain a JSON object".to_owned())?
            .insert(
                provider.to_owned(),
                serde_json::json!({ "type": "api_key", "key": api_key }),
            );
        write_json(&auth_path, &auth)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&auth_path, fs::Permissions::from_mode(0o600))
                .map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

fn save_custom_provider(
    provider: &str,
    api: &str,
    base_url: &str,
    api_key: &str,
    model_ids: &[String],
) -> Result<(), String> {
    let directory = agent_dir();
    fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let models_path = directory.join("models.json");
    let mut models = read_json(&models_path);
    configure_custom_provider(&mut models, provider, api, base_url, model_ids)?;
    write_json(&models_path, &models)?;

    if !api_key.is_empty() {
        let auth_path = directory.join("auth.json");
        let mut auth = read_json(&auth_path);
        auth.as_object_mut()
            .ok_or_else(|| "Pi auth.json must contain a JSON object".to_owned())?
            .insert(
                provider.to_owned(),
                serde_json::json!({ "type": "api_key", "key": api_key }),
            );
        write_json(&auth_path, &auth)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&auth_path, fs::Permissions::from_mode(0o600))
                .map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

fn configure_custom_provider(
    models: &mut serde_json::Value,
    provider: &str,
    api: &str,
    base_url: &str,
    model_ids: &[String],
) -> Result<(), String> {
    if provider.is_empty()
        || !provider
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "-_.".contains(character))
    {
        return Err(
            "Provider ID must use letters, numbers, dashes, underscores, or dots".to_owned(),
        );
    }
    if base_url.is_empty() {
        return Err("A base URL is required for a custom provider".to_owned());
    }
    if !matches!(
        api,
        "openai-completions" | "openai-responses" | "anthropic-messages" | "google-generative-ai"
    ) {
        return Err("Choose a Pi-supported API type".to_owned());
    }
    let model_ids = model_ids
        .iter()
        .map(|model| model.trim())
        .filter(|model| !model.is_empty())
        .collect::<Vec<_>>();
    if model_ids.is_empty() {
        return Err("Add at least one model ID".to_owned());
    }

    let providers = models
        .as_object_mut()
        .ok_or_else(|| "Pi models.json must contain a JSON object".to_owned())?
        .entry("providers")
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()
        .ok_or_else(|| "Pi models.json providers must contain a JSON object".to_owned())?;
    let config = providers
        .entry(provider)
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()
        .ok_or_else(|| format!("Pi provider {provider} must contain a JSON object"))?;
    config.insert("baseUrl".to_owned(), base_url.into());
    config.insert("api".to_owned(), api.into());
    config.insert(
        "models".to_owned(),
        serde_json::Value::Array(
            model_ids
                .into_iter()
                .map(|id| serde_json::json!({ "id": id }))
                .collect(),
        ),
    );
    Ok(())
}

fn save_mcp_server(name: &str, command: &str, args: &[String], url: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("Enter a name for the MCP server".to_owned());
    }
    if command.is_empty() == url.is_empty() {
        return Err("Enter either a command or an HTTP URL".to_owned());
    }
    let directory = agent_dir();
    fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let path = directory.join("mcp.json");
    let mut config = read_json(&path);
    configure_mcp_server(&mut config, name, command, args, url)?;
    write_json(&path, &config)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn configure_mcp_server(
    config: &mut serde_json::Value,
    name: &str,
    command: &str,
    args: &[String],
    url: &str,
) -> Result<(), String> {
    let servers = config
        .as_object_mut()
        .ok_or_else(|| "Pi mcp.json must contain a JSON object".to_owned())?
        .entry("mcpServers")
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()
        .ok_or_else(|| "Pi mcp.json mcpServers must contain a JSON object".to_owned())?;
    let server = if url.is_empty() {
        serde_json::json!({
            "command": command,
            "args": args.iter().map(|arg| arg.trim()).filter(|arg| !arg.is_empty()).collect::<Vec<_>>()
        })
    } else {
        serde_json::json!({ "url": url })
    };
    servers.insert(name.to_owned(), server);
    Ok(())
}

fn delete_mcp_server(name: &str) -> Result<(), String> {
    let path = agent_dir().join("mcp.json");
    let mut config = read_json(&path);
    if let Some(servers) = config
        .get_mut("mcpServers")
        .and_then(serde_json::Value::as_object_mut)
    {
        servers.remove(name);
    }
    if path.exists() {
        write_json(&path, &config)?;
    }
    Ok(())
}

fn write_json(path: &Path, value: &serde_json::Value) -> Result<(), String> {
    let contents = serde_json::to_vec_pretty(value).map_err(|error| error.to_string())?;
    let temporary = path.with_extension("json.atlas-tmp");
    fs::write(&temporary, contents).map_err(|error| error.to_string())?;
    fs::rename(temporary, path).map_err(|error| error.to_string())
}

fn runtime_setup_message(error: &ProcessError) -> String {
    match error {
        ProcessError::Spawn { source, .. } if source.kind() == std::io::ErrorKind::NotFound => {
            format!(
                "Pi is not installed or is not on PATH. Install @earendil-works/pi-coding-agent, or set {PI_BINARY_ENVIRONMENT_VARIABLE} to the Pi executable."
            )
        }
        _ => format!("Compass could not validate Pi: {error}"),
    }
}

#[cfg(test)]
#[path = "runtime_tests.rs"]
mod tests;
