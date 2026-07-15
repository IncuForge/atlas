use serde_json::{Map, Value};
use thiserror::Error;

use crate::protocol::{Event, ExtensionUiRequest, Incoming};

pub const DEFAULT_MAX_RECORD_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Error)]
pub enum DecodeError {
    #[error("Pi RPC emitted an empty JSONL record")]
    EmptyRecord,
    #[error("Pi RPC record exceeded the {max_bytes} byte limit")]
    RecordTooLarge { max_bytes: usize },
    #[error("Pi RPC stream ended with an unterminated JSONL record")]
    UnterminatedRecord,
    #[error("Pi RPC record must be a JSON object")]
    ExpectedObject,
    #[error("Pi RPC record is missing a string 'type' field")]
    MissingType,
    #[error("Pi RPC record is missing a string '{field}' field")]
    MissingStringField { field: &'static str },
    #[error("Pi RPC record contains invalid JSON: {0}")]
    InvalidJson(#[from] serde_json::Error),
}

pub fn decode_record(record: &[u8]) -> Result<Incoming, DecodeError> {
    if record.is_empty() {
        return Err(DecodeError::EmptyRecord);
    }

    let value: Value = serde_json::from_slice(record)?;
    let Value::Object(mut fields) = value else {
        return Err(DecodeError::ExpectedObject);
    };
    let kind = take_string(&mut fields, "type").ok_or(DecodeError::MissingType)?;

    match kind.as_str() {
        "response" => {
            fields.insert("type".to_owned(), Value::String(kind));
            Ok(Incoming::Response(serde_json::from_value(Value::Object(
                fields,
            ))?))
        }
        "extension_ui_request" => {
            let id = take_string(&mut fields, "id")
                .ok_or(DecodeError::MissingStringField { field: "id" })?;
            let method = take_string(&mut fields, "method")
                .ok_or(DecodeError::MissingStringField { field: "method" })?;
            Ok(Incoming::ExtensionUiRequest(ExtensionUiRequest {
                id,
                method,
                fields,
            }))
        }
        _ => Ok(Incoming::Event(Event { kind, fields })),
    }
}

fn take_string(fields: &mut Map<String, Value>, key: &str) -> Option<String> {
    fields.remove(key)?.as_str().map(ToOwned::to_owned)
}

#[derive(Debug)]
pub struct JsonlDecoder {
    buffer: Vec<u8>,
    max_record_bytes: usize,
}

impl Default for JsonlDecoder {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_RECORD_BYTES)
    }
}

impl JsonlDecoder {
    pub fn new(max_record_bytes: usize) -> Self {
        Self {
            buffer: Vec::new(),
            max_record_bytes,
        }
    }

    pub fn push(&mut self, bytes: &[u8]) -> Vec<Result<Incoming, DecodeError>> {
        self.buffer.extend_from_slice(bytes);
        let mut messages = Vec::new();

        while let Some(newline) = self.buffer.iter().position(|byte| *byte == b'\n') {
            let mut record: Vec<u8> = self.buffer.drain(..=newline).collect();
            record.pop();
            if record.last() == Some(&b'\r') {
                record.pop();
            }
            if record.len() > self.max_record_bytes {
                messages.push(Err(DecodeError::RecordTooLarge {
                    max_bytes: self.max_record_bytes,
                }));
            } else {
                messages.push(decode_record(&record));
            }
        }

        if self.buffer.len() > self.max_record_bytes {
            self.buffer.clear();
            messages.push(Err(DecodeError::RecordTooLarge {
                max_bytes: self.max_record_bytes,
            }));
        }

        messages
    }

    pub fn finish(&mut self) -> Result<(), DecodeError> {
        if self.buffer.is_empty() {
            Ok(())
        } else {
            self.buffer.clear();
            Err(DecodeError::UnterminatedRecord)
        }
    }
}

#[cfg(test)]
#[path = "codec_tests.rs"]
mod tests;
