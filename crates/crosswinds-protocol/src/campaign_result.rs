use serde::{Deserialize, Serialize};

use crate::{RoomMode, ServerTick, Team};

/// Published by the authoritative Campaign room for the matchmaker to commit.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq, Serialize)]
pub struct CampaignResult {
    pub version: u16,
    pub winner: Team,
    pub bridge_story: Vec<BridgeOpening>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub combat: Option<CampaignCombat>,
}

/// Authoritative combat totals in reservation seat order.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq, Serialize)]
pub struct CampaignCombat {
    pub duration_seconds: u32,
    #[serde(default)]
    pub map_name: Option<String>,
    pub seats: [CombatRecord; 10],
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pairs: Vec<CombatLink>,
}

/// Seat indices follow the reservation order. Kill counts are directional.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq, Serialize)]
pub struct CombatLink {
    pub first: u8,
    pub second: u8,
    pub shared_assists: u32,
    pub first_kills: u32,
    pub second_kills: u32,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq, Serialize)]
pub struct CombatRecord {
    pub kills: u32,
    pub deaths: u32,
    pub assists: u32,
    #[serde(default)]
    pub hero_name: Option<String>,
}

impl CampaignResult {
    pub const VERSION: u16 = 1;

    pub fn winner_index(&self) -> i16 {
        match self.winner {
            Team::Tide => 0,
            Team::Gale => 1,
        }
    }
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq, Serialize)]
pub struct BridgeOpening {
    pub team: Team,
    pub opened: ServerTick,
    pub closed: Option<ServerTick>,
    pub closed_ordinal: Option<u16>,
    pub crossings: Vec<BridgeCrossing>,
    pub towers: Vec<BridgeTowerFall>,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq, Serialize)]
pub struct BridgeCrossing {
    pub team: Team,
    pub tick: ServerTick,
    pub ordinal: u16,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq, Serialize)]
pub struct BridgeTowerFall {
    pub team: Team,
    pub lane: String,
    pub line: String,
    pub tick: ServerTick,
    pub ordinal: u16,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Season {
    pub id: i32,
    pub finalized: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Standing {
    pub public_tag: String,
    pub handle: String,
    pub rank: Option<i64>,
    pub score: i32,
    pub wins: i32,
    pub losses: i32,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct StandingsPage {
    pub season: i32,
    pub offset: i64,
    pub placement_matches: i32,
    pub has_more: bool,
    pub rows: Vec<Standing>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct MatchSummary {
    pub match_id: String,
    #[serde(default)]
    pub mode: RoomMode,
    pub winner: Team,
    pub season: Option<i32>,
    pub recorded_at: String,
    /// Outcome for the viewed player when listed in their match history.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player_won: Option<bool>,
    #[serde(default)]
    pub map_name: Option<String>,
    #[serde(default)]
    pub hero_name: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PublicPlayer {
    pub public_tag: String,
    pub handle: String,
    pub standing: Option<Standing>,
    pub wins: i64,
    pub losses: i64,
    pub matches: Vec<MatchSummary>,
    #[serde(default)]
    pub recent: RecentCampaign,
    #[serde(default)]
    pub relationships: Relationships,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arena_relationships: Option<Relationships>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Relationships {
    pub besties: Vec<PlayerRelationship>,
    pub haters: Vec<PlayerRelationship>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PlayerRelationship {
    pub public_tag: String,
    pub handle: String,
    pub shared_assists: u32,
    pub party_occasions: u32,
    pub opposing_matches: u32,
    pub kills: u32,
    pub deaths: u32,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct RecentCampaign {
    pub wins: i64,
    pub losses: i64,
    pub tracked_matches: i64,
    pub kills: i64,
    pub deaths: i64,
    pub assists: i64,
    pub playtime_seconds: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct MatchSeat {
    pub player: Option<String>,
    pub handle: Option<String>,
    pub team: Team,
    pub score_before: Option<i32>,
    pub score_after: Option<i32>,
    #[serde(default)]
    pub hero_name: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub kda: Option<MatchKda>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct MatchKda {
    pub kills: i64,
    pub deaths: i64,
    pub assists: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PublicMatch {
    pub summary: MatchSummary,
    pub seats: Vec<MatchSeat>,
    pub bridge_story: Option<Vec<BridgeOpening>>,
}
