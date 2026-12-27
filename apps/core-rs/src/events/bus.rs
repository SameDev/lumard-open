use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::broadcast;
use uuid::Uuid;

/// Matches the packages/contracts event shape — same field names (camelCase
/// over the wire) used by the desktop.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LumardEvent {
    pub event_id: String,
    pub timestamp: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    pub payload: Value,
}

impl LumardEvent {
    pub fn new(kind: impl Into<String>, session_id: Option<String>, payload: Value) -> Self {
        LumardEvent {
            event_id: Uuid::new_v4().to_string(),
            timestamp: Utc::now().to_rfc3339(),
            kind: kind.into(),
            session_id,
            payload,
        }
    }
}

/// Every publisher sends events to a broadcast channel; each open
/// /v1/events WebSocket has its own receiver, while the server also persists
/// the event into the `events` table.
#[derive(Clone)]
pub struct EventBus {
    sender: broadcast::Sender<LumardEvent>,
}

impl EventBus {
    pub fn new() -> Self {
        let (sender, _receiver) = broadcast::channel(256);
        EventBus { sender }
    }

    pub fn publish(&self, event: LumardEvent) {
        // No subscribers is not an error.
        let _ = self.sender.send(event);
    }

    pub fn subscribe(&self) -> broadcast::Receiver<LumardEvent> {
        self.sender.subscribe()
    }
}

impl Default for EventBus {
    fn default() -> Self {
        Self::new()
    }
}
