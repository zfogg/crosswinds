use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::RoomMode;

/// Role numbers follow the simulation's stable Top, Jungler, Mid, Support, ADC order.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct QueueEntry {
    #[serde(default)]
    pub mode: RoomMode,
    pub primary: Option<u8>,
    pub secondary: Option<u8>,
    pub max_ping_ms: u16,
    pub region_ping_ms: BTreeMap<String, u16>,
    pub party: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct QueueRegion {
    pub name: String,
    pub probe: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum QueueStatus {
    #[default]
    Idle,
    Party {
        #[serde(default)]
        mode: RoomMode,
        joined: u8,
    },
    Searching {
        #[serde(default)]
        mode: RoomMode,
        age_secs: u64,
    },
    Ready {
        #[serde(default)]
        mode: RoomMode,
        match_id: String,
        age_secs: u64,
        remaining_secs: u64,
        accepted: u8,
        you_accepted: bool,
    },
    Starting {
        #[serde(default)]
        mode: RoomMode,
    },
    Assigned {
        #[serde(default)]
        mode: RoomMode,
        match_id: String,
        role: u8,
        seat: u8,
        invitation: Vec<u8>,
    },
}

impl QueueStatus {
    pub fn mode(&self) -> Option<RoomMode> {
        match *self {
            Self::Idle => None,
            Self::Party { mode, .. }
            | Self::Searching { mode, .. }
            | Self::Ready { mode, .. }
            | Self::Starting { mode }
            | Self::Assigned { mode, .. } => Some(mode),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ReadyAnswer {
    pub match_id: String,
    pub accept: bool,
}
