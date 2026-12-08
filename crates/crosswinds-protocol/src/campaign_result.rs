use serde::{Deserialize, Serialize};

use crate::{ServerTick, Team};

/// Published by the authoritative Campaign room for the matchmaker to commit.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq, Serialize)]
pub struct CampaignResult {
    pub version: u16,
    pub winner: Team,
    pub bridge_story: Vec<BridgeOpening>,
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
    pub winner: Team,
    pub season: Option<i32>,
    pub recorded_at: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PublicPlayer {
    pub public_tag: String,
    pub handle: String,
    pub standing: Option<Standing>,
    pub wins: i64,
    pub losses: i64,
    pub matches: Vec<MatchSummary>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct MatchSeat {
    pub player: Option<String>,
    pub handle: Option<String>,
    pub team: Team,
    pub score_before: Option<i32>,
    pub score_after: Option<i32>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PublicMatch {
    pub summary: MatchSummary,
    pub seats: Vec<MatchSeat>,
    pub bridge_story: Option<Vec<BridgeOpening>>,
}
