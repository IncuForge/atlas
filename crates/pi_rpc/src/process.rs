use std::collections::VecDeque;
use std::ffi::OsString;
use std::io;
use std::path::PathBuf;
use std::process::ExitStatus;

pub use async_process::ChildStderr;

use async_process::{Child, ChildStdin, ChildStdout, Stdio};
use futures_lite::io::{AsyncReadExt as _, AsyncWriteExt as _};
use thiserror::Error;

use crate::{Command, DecodeError, Incoming, JsonlDecoder, encode_command};

const TESTED_PI_MAJOR: u64 = 0;
const TESTED_PI_MINOR: u64 = 80;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PiVersion {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub display: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PiCompatibility {
    RequiresUpgrade,
    Tested,
    NewerUntested,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PiRuntimeProbe {
    pub binary: PathBuf,
    pub version: PiVersion,
    pub compatibility: PiCompatibility,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PiLaunchOptions {
    pub binary: PathBuf,
    pub path_env: Option<OsString>,
    pub working_directory: Option<PathBuf>,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub models: Vec<String>,
    pub session_name: Option<String>,
    pub session_file: Option<PathBuf>,
    pub session_directory: Option<PathBuf>,
    pub persist_session: bool,
    pub excluded_tools: Vec<String>,
    pub disable_skills: bool,
    pub skills: Vec<PathBuf>,
    pub environment: Vec<(OsString, OsString)>,
}

impl Default for PiLaunchOptions {
    fn default() -> Self {
        Self {
            binary: PathBuf::from("pi"),
            path_env: None,
            working_directory: None,
            provider: None,
            model: None,
            models: Vec::new(),
            session_name: None,
            session_file: None,
            session_directory: None,
            persist_session: true,
            excluded_tools: Vec::new(),
            disable_skills: false,
            skills: Vec::new(),
            environment: Vec::new(),
        }
    }
}

impl PiLaunchOptions {
    pub fn arguments(&self) -> Vec<OsString> {
        let mut arguments = vec![OsString::from("--mode"), OsString::from("rpc")];
        push_option(&mut arguments, "--provider", self.provider.as_deref());
        push_option(&mut arguments, "--model", self.model.as_deref());
        if !self.models.is_empty() {
            arguments.push(OsString::from("--models"));
            arguments.push(OsString::from(self.models.join(",")));
        }
        push_option(&mut arguments, "--name", self.session_name.as_deref());
        if let Some(session_file) = &self.session_file {
            arguments.push(OsString::from("--session"));
            arguments.push(session_file.as_os_str().to_owned());
        }
        if !self.persist_session {
            arguments.push(OsString::from("--no-session"));
        }
        if let Some(directory) = &self.session_directory {
            arguments.push(OsString::from("--session-dir"));
            arguments.push(directory.as_os_str().to_owned());
        }
        if !self.excluded_tools.is_empty() {
            arguments.push(OsString::from("--exclude-tools"));
            arguments.push(OsString::from(self.excluded_tools.join(",")));
        }
        if self.disable_skills {
            arguments.push(OsString::from("--no-skills"));
        }
        for skill in &self.skills {
            arguments.push(OsString::from("--skill"));
            arguments.push(skill.as_os_str().to_owned());
        }
        arguments
    }

    pub fn spawn(&self) -> Result<PiProcess, ProcessError> {
        PiProcess::spawn(self)
    }

    pub async fn probe(&self) -> Result<PiRuntimeProbe, ProcessError> {
        let mut command = command::r#async::Command::new(&self.binary);
        command.arg("--version").kill_on_drop(true);
        if let Some(path) = &self.path_env {
            command.env("PATH", path);
        }
        let output = command
            .output()
            .await
            .map_err(|source| ProcessError::Spawn {
                binary: self.binary.clone(),
                source,
            })?;
        if !output.status.success() {
            return Err(ProcessError::ProbeFailed {
                binary: self.binary.clone(),
                status: output.status.to_string(),
                stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
            });
        }

        let version_output = String::from_utf8_lossy(&output.stdout);
        let version =
            parse_pi_version(&version_output).ok_or_else(|| ProcessError::UnrecognizedVersion {
                output: version_output.trim().to_owned(),
            })?;
        let compatibility = compatibility_for(&version);
        Ok(PiRuntimeProbe {
            binary: self.binary.clone(),
            version,
            compatibility,
        })
    }
}

fn push_option(arguments: &mut Vec<OsString>, flag: &str, value: Option<&str>) {
    if let Some(value) = value {
        arguments.push(OsString::from(flag));
        arguments.push(OsString::from(value));
    }
}

#[derive(Debug, Error)]
pub enum ProcessError {
    #[error("failed to start Pi at {binary}: {source}")]
    Spawn {
        binary: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("Pi process did not expose its {0} pipe")]
    MissingPipe(&'static str),
    #[error("Pi version probe failed for {binary} with {status}: {stderr}")]
    ProbeFailed {
        binary: PathBuf,
        status: String,
        stderr: String,
    },
    #[error("Pi returned an unrecognized version string: {output}")]
    UnrecognizedVersion { output: String },
    #[error("failed to encode a Pi RPC command: {0}")]
    Encode(#[from] serde_json::Error),
    #[error("Pi RPC I/O failed: {0}")]
    Io(#[from] io::Error),
    #[error("Pi RPC protocol failed: {0}")]
    Decode(#[from] DecodeError),
}

fn parse_pi_version(output: &str) -> Option<PiVersion> {
    output.split_whitespace().find_map(|word| {
        let candidate = word.trim_start_matches('v');
        let core = candidate.split(['-', '+']).next()?;
        let mut components = core.split('.');
        let major = components.next()?.parse().ok()?;
        let minor = components.next()?.parse().ok()?;
        let patch = components.next()?.parse().ok()?;
        Some(PiVersion {
            major,
            minor,
            patch,
            display: candidate.to_owned(),
        })
    })
}

fn compatibility_for(version: &PiVersion) -> PiCompatibility {
    match (version.major, version.minor).cmp(&(TESTED_PI_MAJOR, TESTED_PI_MINOR)) {
        std::cmp::Ordering::Less => PiCompatibility::RequiresUpgrade,
        std::cmp::Ordering::Equal => PiCompatibility::Tested,
        std::cmp::Ordering::Greater => PiCompatibility::NewerUntested,
    }
}

pub struct PiProcess {
    child: Child,
    writer: Option<PiWriter>,
    reader: Option<PiReader>,
    stderr: Option<ChildStderr>,
}

pub struct PiWriter {
    stdin: ChildStdin,
}

pub struct PiReader {
    stdout: ChildStdout,
    decoder: JsonlDecoder,
    queued: VecDeque<Result<Incoming, DecodeError>>,
}

impl std::fmt::Debug for PiProcess {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PiProcess")
            .field("process_id", &self.child.id())
            .finish_non_exhaustive()
    }
}

impl PiProcess {
    fn spawn(options: &PiLaunchOptions) -> Result<Self, ProcessError> {
        let mut command = command::r#async::Command::new(&options.binary);
        command
            .args(options.arguments())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if let Some(path) = &options.path_env {
            command.env("PATH", path);
        }
        for (key, value) in &options.environment {
            command.env(key, value);
        }
        if let Some(directory) = &options.working_directory {
            command.current_dir(directory);
        }

        let mut child = command.spawn().map_err(|source| ProcessError::Spawn {
            binary: options.binary.clone(),
            source,
        })?;
        let stdin = child
            .stdin
            .take()
            .ok_or(ProcessError::MissingPipe("stdin"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or(ProcessError::MissingPipe("stdout"))?;
        let stderr = child.stderr.take();

        Ok(Self {
            child,
            writer: Some(PiWriter { stdin }),
            reader: Some(PiReader {
                stdout,
                decoder: JsonlDecoder::default(),
                queued: VecDeque::new(),
            }),
            stderr,
        })
    }

    pub fn process_id(&self) -> u32 {
        self.child.id()
    }

    pub fn take_stderr(&mut self) -> Option<ChildStderr> {
        self.stderr.take()
    }

    pub fn take_writer(&mut self) -> Option<PiWriter> {
        self.writer.take()
    }

    pub fn take_reader(&mut self) -> Option<PiReader> {
        self.reader.take()
    }

    pub fn try_status(&mut self) -> io::Result<Option<ExitStatus>> {
        self.child.try_status()
    }

    pub fn terminate(&mut self) -> io::Result<()> {
        self.child.kill()
    }
}

impl PiWriter {
    pub async fn send(&mut self, command: &Command) -> Result<(), ProcessError> {
        self.stdin.write_all(&encode_command(command)?).await?;
        self.stdin.flush().await?;
        Ok(())
    }
}

impl PiReader {
    pub async fn next_message(&mut self) -> Result<Option<Incoming>, ProcessError> {
        loop {
            if let Some(message) = self.queued.pop_front() {
                return message.map(Some).map_err(ProcessError::from);
            }

            let mut buffer = [0_u8; 8 * 1024];
            let bytes_read = self.stdout.read(&mut buffer).await?;
            if bytes_read == 0 {
                self.decoder.finish()?;
                return Ok(None);
            }
            self.queued.extend(self.decoder.push(&buffer[..bytes_read]));
        }
    }
}

#[cfg(test)]
#[path = "process_tests.rs"]
mod tests;
