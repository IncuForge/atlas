//! Protocol primitives for integrating Atlas with an unmodified Pi RPC process.
//!
//! Pi RPC is a strict LF-delimited JSON protocol over a child process's standard input and output.
//! This crate deliberately contains no Pi implementation code and does not depend on a Pi source
//! checkout.

mod codec;
mod process;
mod protocol;

pub use codec::{DEFAULT_MAX_RECORD_BYTES, DecodeError, JsonlDecoder, decode_record};
pub use process::{
    ChildStderr, PiCompatibility, PiLaunchOptions, PiProcess, PiReader, PiRuntimeProbe, PiVersion,
    PiWriter, ProcessError,
};
pub use protocol::{
    Command, Event, ExtensionUiRequest, ImageContent, Incoming, QueueMode, RequestId, Response,
    StreamingBehavior, ThinkingLevel, encode_command,
};
