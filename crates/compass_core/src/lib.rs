//! Backend-neutral session events for the Compass interface.

mod events;
mod models;
mod session;

pub use events::{AssistantDeltaKind, CompassEvent, normalize_incoming};
pub use models::{
    CompassCommandInfo, CompassContextUsage, CompassModelInfo, CompassRpcState,
    CompassSessionStats, decode_available_models, decode_available_thinking_levels,
    decode_commands, decode_rpc_state, decode_session_stats,
};
pub use session::{CompassReader, CompassSession, CompassWriter};
