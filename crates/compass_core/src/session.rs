use pi_rpc::{
    Command, ImageContent, PiLaunchOptions, PiProcess, PiReader, PiWriter, ProcessError, RequestId,
    StreamingBehavior, ThinkingLevel,
};

use crate::{CompassEvent, normalize_incoming};

pub struct CompassSession {
    process: PiProcess,
    writer: CompassWriter,
    reader: CompassReader,
}

pub struct CompassWriter {
    writer: PiWriter,
}

pub struct CompassReader {
    reader: PiReader,
}

impl CompassSession {
    pub fn launch(options: &PiLaunchOptions) -> Result<Self, ProcessError> {
        let mut process = options.spawn()?;
        let writer = process
            .take_writer()
            .ok_or(ProcessError::MissingPipe("stdin"))?;
        let reader = process
            .take_reader()
            .ok_or(ProcessError::MissingPipe("stdout"))?;
        Ok(Self {
            process,
            writer: CompassWriter { writer },
            reader: CompassReader { reader },
        })
    }

    pub fn into_parts(self) -> (PiProcess, CompassWriter, CompassReader) {
        (self.process, self.writer, self.reader)
    }
}

impl CompassWriter {
    pub async fn get_state(&mut self, id: Option<RequestId>) -> Result<(), ProcessError> {
        self.writer.send(&Command::GetState { id }).await
    }

    pub async fn get_available_models(
        &mut self,
        id: Option<RequestId>,
    ) -> Result<(), ProcessError> {
        self.writer.send(&Command::GetAvailableModels { id }).await
    }

    pub async fn get_commands(&mut self, id: Option<RequestId>) -> Result<(), ProcessError> {
        self.writer.send(&Command::GetCommands { id }).await
    }

    pub async fn get_session_stats(&mut self, id: Option<RequestId>) -> Result<(), ProcessError> {
        self.writer.send(&Command::GetSessionStats { id }).await
    }

    pub async fn prompt(
        &mut self,
        id: Option<RequestId>,
        message: impl Into<String>,
        images: Vec<ImageContent>,
        streaming_behavior: Option<StreamingBehavior>,
    ) -> Result<(), ProcessError> {
        self.writer
            .send(&Command::Prompt {
                id,
                message: message.into(),
                images,
                streaming_behavior,
            })
            .await
    }

    pub async fn abort(&mut self, id: Option<RequestId>) -> Result<(), ProcessError> {
        self.writer.send(&Command::Abort { id }).await
    }

    pub async fn set_model(
        &mut self,
        id: Option<RequestId>,
        provider: impl Into<String>,
        model_id: impl Into<String>,
    ) -> Result<(), ProcessError> {
        self.writer
            .send(&Command::SetModel {
                id,
                provider: provider.into(),
                model_id: model_id.into(),
            })
            .await
    }

    pub async fn set_thinking_level(
        &mut self,
        id: Option<RequestId>,
        level: ThinkingLevel,
    ) -> Result<(), ProcessError> {
        self.writer
            .send(&Command::SetThinkingLevel { id, level })
            .await
    }

    pub async fn compact(
        &mut self,
        id: Option<RequestId>,
        custom_instructions: Option<String>,
    ) -> Result<(), ProcessError> {
        self.writer
            .send(&Command::Compact {
                id,
                custom_instructions,
            })
            .await
    }

    pub async fn send(&mut self, command: &Command) -> Result<(), ProcessError> {
        self.writer.send(command).await
    }
}

impl CompassReader {
    pub async fn next_event(&mut self) -> Result<Option<CompassEvent>, ProcessError> {
        self.reader
            .next_message()
            .await
            .map(|message| message.map(normalize_incoming))
    }
}
