//! HTTP types for Campaign authentication and public profiles.

use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize)]
pub struct SessionRequest {
    pub playfab_session_ticket: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legacy_credential: Option<String>,
}

#[derive(Deserialize, Serialize)]
pub struct AccountSession {
    pub access_token: String,
    /// UTC RFC 3339.
    pub expires_at: String,
    pub player: PlayerProfile,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct PlayerProfile {
    /// Durable account UUID, independent of the player's seat in a room.
    pub player_id: String,
    pub display_name: String,
    /// Immutable ID for public profile URLs.
    pub public_tag: String,
    pub handle: String,
}

impl PlayerProfile {
    pub fn new(player_id: String, display_name: String, tag: i64) -> Self {
        let public_tag = format!("{tag:06}");
        let handle = format!("{display_name}#{public_tag}");
        Self {
            player_id,
            display_name,
            public_tag,
            handle,
        }
    }
}

#[derive(Debug, Deserialize, Serialize)]
pub struct RenameProfile {
    pub display_name: String,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct AccountError {
    pub code: String,
    pub message: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_tag_survives_renaming_and_distinguishes_duplicate_names() {
        let first = PlayerProfile::new("account-a".into(), "Stormcrow".into(), 4821);
        let duplicate = PlayerProfile::new("account-b".into(), "Stormcrow".into(), 4822);
        let renamed = PlayerProfile::new("account-a".into(), "Sunbird".into(), 4821);
        assert_eq!(first.handle, "Stormcrow#004821");
        assert_ne!(first.handle, duplicate.handle);
        assert_eq!(first.player_id, renamed.player_id);
        assert_eq!(first.public_tag, renamed.public_tag);
        assert_eq!(renamed.handle, "Sunbird#004821");
    }

    #[test]
    fn public_tags_grow_past_six_digits_without_changing_existing_tags() {
        let profile = PlayerProfile::new("account-a".into(), "Stormcrow".into(), 1_000_000);
        assert_eq!(profile.public_tag, "1000000");
    }
}
