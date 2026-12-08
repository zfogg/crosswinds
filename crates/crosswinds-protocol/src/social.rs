use serde::{Deserialize, Serialize};

use crate::matchmaking::QueueEntry;

pub const FRIEND_LIMIT: usize = 256;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SocialPlayer {
    pub tag: String,
    pub handle: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct PartyMember {
    pub player: SocialPlayer,
    pub role: u8,
    pub leader: bool,
    pub ready: bool,
    pub queued: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Party {
    #[serde(default)]
    pub id: String,
    pub members: Vec<PartyMember>,
    pub check: Option<String>,
    #[serde(default)]
    pub coop_check: bool,
    pub queued: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct PartyMessage {
    pub id: i64,
    pub sender: SocialPlayer,
    pub body: String,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct SocialState {
    pub friends: Vec<SocialPlayer>,
    /// Public tags of accepted friends with an active client presence lease.
    #[serde(default)]
    pub online_friends: Vec<String>,
    pub incoming_requests: Vec<SocialPlayer>,
    pub outgoing_requests: Vec<SocialPlayer>,
    pub invites: Vec<SocialPlayer>,
    pub party: Option<Party>,
    #[serde(default)]
    pub messages: Vec<PartyMessage>,
    #[serde(default)]
    pub blocked: Vec<String>,
    #[serde(default)]
    pub mutes: Vec<PlayerMute>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct PlayerMute {
    pub tag: String,
    pub text: bool,
    pub voice: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReportReason {
    Harassment,
    Cheating,
    InappropriateName,
    Other,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MuteChannel {
    Voice,
    Text,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum SocialAction {
    Report {
        tag: String,
        reason: ReportReason,
    },
    Mute {
        tag: String,
        channel: MuteChannel,
        muted: bool,
    },
    RequestFriend {
        handle: String,
    },
    AcceptFriend {
        tag: String,
    },
    RemoveFriend {
        tag: String,
    },
    CreateParty,
    Invite {
        tag: String,
    },
    AcceptInvite {
        tag: String,
    },
    DeclineInvite {
        tag: String,
    },
    Leave,
    RemoveMember {
        tag: String,
    },
    Promote {
        tag: String,
    },
    Claim {
        role: u8,
    },
    SwapWithBench {
        role: u8,
    },
    StartCheck,
    StartCoop,
    SendMessage {
        party_id: String,
        body: String,
    },
    SetChatBlock {
        tag: String,
        blocked: bool,
    },
    ReportMessage {
        id: i64,
    },
    Ready {
        check: String,
        preferences: QueueEntry,
    },
    CancelCheck {
        check: String,
    },
    Launch {
        check: String,
    },
}
